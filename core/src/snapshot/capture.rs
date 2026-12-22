// Deciding what an operation is about to destroy, and storing it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;

use super::{
    cleanup_for, new_id, now_ms, snapshot_dir, snapshot_failed, write_manifest, Env, FileEntry, Manifest, ABSENT,
};
use crate::svn::conflict::sha256_hex;
use crate::svn::executor::{execute_svn, SvnError};
use crate::svn::operations::{self as ops, normalize_diff_target};
use crate::svn::types::SvnStatus;

/// One item the snapshot has to keep.
#[derive(Debug, Clone)]
pub struct Planned {
    pub path: String,
    /// `file` or `dir`.
    pub node: &'static str,
    pub status: String,
    pub history: bool,
    pub want_props: bool,
    /// Where the content comes from (None: nothing to store).
    pub source: Option<PathBuf>,
    pub mine: bool,
    pub conflict_kind: Option<String>,
    pub changelist: Option<String>,
}

/// A snapshot being written; `finish` or `abandon` it once the operation is over.
pub struct Capture {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

pub(crate) fn norm(path: &str) -> String {
    path.trim_start_matches("./").replace('\\', "/").trim_end_matches('/').to_string()
}

fn recordable(status: &SvnStatus) -> bool {
    matches!(
        status.status_code.as_str(),
        "modified" | "added" | "deleted" | "replaced" | "conflicted"
    ) || props_changed(status)
        || status.conflict_kind.is_some()
}

fn props_changed(status: &SvnStatus) -> bool {
    !matches!(status.prop_status.as_str(), "" | "none" | "normal")
}

pub(crate) fn planned_from_status(root: &Path, entry: &SvnStatus) -> Planned {
    let path = norm(&entry.path);
    let full = root.join(&path);
    let conflicted = entry.conflict_kind.is_some() || entry.status_code == "conflicted";
    let status = if conflicted { "conflicted".to_string() } else { entry.status_code.clone() };
    let is_dir = full.is_dir();
    let mine_file = PathBuf::from(format!("{}.mine", full.to_string_lossy()));
    let (source, mine) = if is_dir || entry.status_code == "deleted" {
        (None, false)
    } else if conflicted && mine_file.is_file() {
        (Some(mine_file), true)
    } else if full.is_file() {
        (Some(full), false)
    } else {
        (None, false)
    };
    Planned {
        path,
        node: if is_dir { "dir" } else { "file" },
        status,
        history: entry.history,
        want_props: props_changed(entry),
        source,
        mine,
        conflict_kind: entry.conflict_kind.clone(),
        changelist: entry.changelist.clone(),
    }
}

/// Pick the changed items below `targets` out of a status listing. A directory is expanded
/// when `recursive` says so or when it is gone from disk; a plain file is just itself.
fn plan_from_status(
    root: &Path,
    entries: &[SvnStatus],
    targets: &[String],
    recursive_dirs: impl Fn(Option<&SvnStatus>) -> bool,
) -> Vec<Planned> {
    let mut out: Vec<Planned> = Vec::new();
    for target in targets {
        let t = norm(target);
        let full = root.join(&t);
        let own = entries.iter().find(|e| norm(&e.path) == t);
        let expand = full.is_dir() && recursive_dirs(own) || !full.exists();
        for entry in entries {
            let p = norm(&entry.path);
            let inside = expand && t != "." && p.starts_with(&format!("{t}/"));
            let inside_root = expand && t == "." && p != ".";
            if (p == t || inside || inside_root) && recordable(entry) && !out.iter().any(|x| x.path == p) {
                out.push(planned_from_status(root, entry));
            }
        }
    }
    out
}

pub async fn plan_revert(wc: &str, files: &[String]) -> Result<Vec<Planned>, SvnError> {
    let entries = ops::status(wc).await?;
    // revert uses -R for added / deleted / replaced directories and for targets gone from disk.
    Ok(plan_from_status(Path::new(wc), &entries, files, |own| {
        own.is_some_and(|e| matches!(e.status_code.as_str(), "added" | "deleted" | "replaced"))
    }))
}

/// Untracked files (a directory is walked) that are about to be moved to the trash.
pub fn plan_unversioned(wc: &str, files: &[String]) -> Vec<Planned> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<Planned>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for entry in items {
            let p = entry.path();
            if entry.file_name() == ".svn" {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push(untracked(rel.to_string_lossy().as_ref(), &p));
            }
        }
    }
    fn untracked(rel: &str, full: &Path) -> Planned {
        Planned {
            path: norm(rel),
            node: "file",
            status: "unversioned".into(),
            history: false,
            want_props: false,
            source: Some(full.to_path_buf()),
            mine: false,
            conflict_kind: None,
            changelist: None,
        }
    }
    let root = Path::new(wc);
    let mut out = Vec::new();
    for file in files {
        let full = root.join(file);
        if full.is_dir() {
            walk(root, &full, &mut out);
        } else if full.is_file() {
            out.push(untracked(file, &full));
        }
    }
    out
}

/// The conflicted items among `files` (a conflicted directory brings its changed children).
pub async fn plan_conflicted(wc: &str, files: &[String]) -> Result<Vec<Planned>, SvnError> {
    let entries = ops::status(wc).await?;
    Ok(plan_from_status(Path::new(wc), &entries, files, |_| true))
}

/// Everything with local changes (what an update merges into, or could be undone back to).
pub async fn plan_update(wc: &str) -> Result<Vec<Planned>, SvnError> {
    let entries = ops::status(wc).await?;
    let root = Path::new(wc);
    Ok(entries
        .iter()
        .filter(|e| recordable(e) && e.conflict_kind.is_none() && e.status_code != "conflicted")
        .map(|e| planned_from_status(root, e))
        .collect())
}

/// Every item with local changes, conflicted ones included (what an undo of a merge throws away).
pub async fn plan_all_changes(wc: &str) -> Result<Vec<Planned>, SvnError> {
    let entries = ops::status(wc).await?;
    let root = Path::new(wc);
    Ok(entries.iter().filter(|e| recordable(e)).map(|e| planned_from_status(root, e)).collect())
}

/// The current state of `files`, whatever it is (used before a restore overwrites them).
pub async fn plan_current(wc: &str, files: &[String]) -> Result<Vec<Planned>, SvnError> {
    let entries = ops::status(wc).await?;
    let root = Path::new(wc);
    let mut out = Vec::new();
    for file in files {
        let p = norm(file);
        let full = root.join(&p);
        let own = entries.iter().find(|e| norm(&e.path) == p);
        let mut planned = match own {
            Some(e) => planned_from_status(root, e),
            None => Planned {
                path: p.clone(),
                node: "file",
                status: "normal".into(),
                history: false,
                want_props: false,
                source: full.is_file().then(|| full.clone()),
                mine: false,
                conflict_kind: None,
                changelist: None,
            },
        };
        // Whatever the status says, the point is the content on disk right now.
        if planned.node == "file" && full.is_file() {
            planned.source = Some(full);
            planned.mine = false;
        }
        out.push(planned);
    }
    Ok(out)
}

pub fn count_files(planned: &[Planned]) -> usize {
    let files = planned.iter().filter(|p| p.node == "file").count();
    if files == 0 {
        planned.len()
    } else {
        files
    }
}

// ---- properties --------------------------------------------------------------

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Parse `svn proplist -v --xml` of one target.
pub fn parse_proplist(xml: &str) -> Result<BTreeMap<String, String>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut props = BTreeMap::new();
    let mut current: Option<(String, bool)> = None;
    let mut value = String::new();
    let attrs = |e: &quick_xml::events::BytesStart| -> Result<(String, bool), SvnError> {
        let (mut name, mut b64) = (String::new(), false);
        for attr in e.attributes().flatten() {
            let v = attr.unescape_value().map_err(|x| SvnError::ParseError(x.to_string()))?.into_owned();
            match attr.key.as_ref() {
                b"name" => name = v,
                b"encoding" => b64 = v == "base64",
                _ => {}
            }
        }
        Ok((name, b64))
    };
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"property" => {
                current = Some(attrs(e)?);
                value.clear();
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"property" => {
                props.insert(attrs(e)?.0, String::new());
            }
            Ok(Event::Text(ref t)) if current.is_some() => {
                value.push_str(&t.unescape().map_err(|x| SvnError::ParseError(x.to_string()))?);
            }
            Ok(Event::CData(ref c)) if current.is_some() => value.push_str(&String::from_utf8_lossy(c)),
            Ok(Event::End(ref e)) if e.name().as_ref() == b"property" => {
                if let Some((name, b64)) = current.take() {
                    let text = if b64 {
                        String::from_utf8_lossy(&base64_decode(&value).unwrap_or_default()).into_owned()
                    } else {
                        std::mem::take(&mut value)
                    };
                    props.insert(name, text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(props)
}

/// All properties of `target` (at `rev` when given). A target svn does not know has none.
pub async fn proplist(wc: &str, target: &str, rev: Option<&str>) -> BTreeMap<String, String> {
    let t = normalize_diff_target(target);
    let mut args = vec!["proplist", "-v", "--xml"];
    if let Some(r) = rev {
        args.extend(["-r", r]);
    }
    args.extend(["--", t.as_str()]);
    match execute_svn(&args, Some(wc)).await {
        Ok(xml) => parse_proplist(&xml).unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    }
}

/// The revision each tracked path is at (`svn info`); a working copy can be mixed-revision, so
/// the root's own revision says little about a file.
pub async fn file_revisions(wc: &str, planned: &[Planned]) -> std::collections::HashMap<String, InfoRevs> {
    let targets: Vec<String> = planned
        .iter()
        .filter(|p| !matches!(p.status.as_str(), "unversioned" | "added") || p.history)
        .map(|p| p.path.clone())
        .collect();
    info_revisions_of(wc, &targets).await
}

/// `(revision, last changed revision)` of a path as `svn info` reports them.
pub type InfoRevs = (u64, Option<u64>);

/// The revision of each of `paths` (those svn knows).
pub async fn revisions_of(wc: &str, paths: &[String]) -> std::collections::HashMap<String, u64> {
    info_revisions_of(wc, paths).await.into_iter().map(|(k, v)| (k, v.0)).collect()
}

/// Revision and last changed revision of each of `paths` (those svn knows).
pub async fn info_revisions_of(wc: &str, paths: &[String]) -> std::collections::HashMap<String, InfoRevs> {
    let mut out = std::collections::HashMap::new();
    let targets: Vec<String> = paths.iter().map(|p| normalize_diff_target(p)).collect();
    for chunk in targets.chunks(100) {
        let mut args: Vec<&str> = vec!["info", "--xml", "--"];
        args.extend(chunk.iter().map(String::as_str));
        match execute_svn(&args, Some(wc)).await {
            Ok(xml) => read_info_revisions(&xml, &mut out),
            // One unknown path fails the whole call: ask again path by path.
            Err(_) if chunk.len() > 1 => {
                for one in chunk {
                    if let Ok(xml) = execute_svn(&["info", "--xml", "--", one.as_str()], Some(wc)).await {
                        read_info_revisions(&xml, &mut out);
                    }
                }
            }
            Err(_) => {}
        }
    }
    out
}

fn read_info_revisions(xml: &str, out: &mut std::collections::HashMap<String, InfoRevs>) {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut cur: Option<(String, u64, Option<u64>)> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"entry" => {
                let (mut path, mut rev) = (None, None);
                for attr in e.attributes().flatten() {
                    let v = attr.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
                    match attr.key.as_ref() {
                        b"path" => path = Some(norm(&v)),
                        b"revision" => rev = v.parse::<u64>().ok(),
                        _ => {}
                    }
                }
                cur = match (path, rev) {
                    (Some(p), Some(r)) => Some((p, r, None)),
                    _ => None,
                };
            }
            // `<commit revision>` inside `<entry>` is the last changed revision.
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"commit" => {
                if let Some(c) = cur.as_mut() {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"revision" {
                            c.2 = attr.unescape_value().ok().and_then(|v| v.parse::<u64>().ok());
                        }
                    }
                }
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"entry" => {
                if let Some((p, r, l)) = cur.take() {
                    out.insert(p, (r, l));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

// ---- writing and finishing ---------------------------------------------------

/// Current content of `full`: (size, digest). The digest is None for files above `max`.
pub fn file_state(full: &Path, max: u64) -> Option<(u64, Option<String>)> {
    let meta = std::fs::metadata(full).ok()?;
    if !meta.is_file() {
        return None;
    }
    if meta.len() > max {
        return Some((meta.len(), None));
    }
    let data = std::fs::read(full).ok()?;
    Some((meta.len(), Some(sha256_hex(&data))))
}

/// Store `planned` as a new snapshot. On any failure the half-written directory is removed and
/// `SvnError::SnapshotFailed` carries the reason.
pub async fn begin(
    env: &Env,
    wc: &str,
    kind: &str,
    title: String,
    planned: Vec<Planned>,
) -> Result<Capture, SvnError> {
    let mut base_rev = ops::info(wc).await.map(|i| i.revision).unwrap_or(0);
    let revisions = file_revisions(wc, &planned).await;
    base_rev = base_rev.max(revisions.values().map(|v| v.0).max().unwrap_or(0));
    let id = new_id();
    let dir = snapshot_dir(&env.config_dir, wc, &id)?;
    let mut props: Vec<Option<BTreeMap<String, String>>> = Vec::new();
    for p in &planned {
        props.push(if p.want_props { Some(proplist(wc, &p.path, None).await) } else { None });
    }
    match write_capture(env, wc, &dir, id, kind, title, base_rev, planned, props, &revisions) {
        Ok(capture) => Ok(capture),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_capture(
    env: &Env,
    wc: &str,
    dir: &Path,
    id: String,
    kind: &str,
    title: String,
    base_rev: u64,
    planned: Vec<Planned>,
    props: Vec<Option<BTreeMap<String, String>>>,
    revisions: &std::collections::HashMap<String, InfoRevs>,
) -> Result<Capture, SvnError> {
    let files_dir = dir.join("files");
    std::fs::create_dir_all(&files_dir).map_err(|e| snapshot_failed(&tr!("无法创建快照目录"), &e))?;
    let mut entries = Vec::new();
    let mut bytes = 0u64;
    let mut next_index = 0u32;
    for (p, props) in planned.into_iter().zip(props) {
        let mut entry = FileEntry {
            path: p.path.clone(),
            node: p.node.to_string(),
            status_before: p.status.clone(),
            history: p.history,
            size: 0,
            stored: true,
            index: None,
            sha_before: None,
            sha_after: None,
            size_after: None,
            props,
            mine: p.mine,
            conflict_kind: p.conflict_kind.clone(),
            base_rev: revisions.get(&p.path).map(|v| v.0),
            last_changed_rev: revisions.get(&p.path).and_then(|v| v.1),
            changelist: p.changelist.clone(),
        };
        if let Some(source) = p.source.as_ref().filter(|s| s.is_file()) {
            let size = std::fs::metadata(source).map_err(|e| snapshot_failed(&tr!("无法读取文件"), &e))?.len();
            entry.size = size;
            if size > env.max_file_bytes {
                entry.stored = false;
            } else {
                let data = std::fs::read(source)
                    .map_err(|e| snapshot_failed(&tr!("无法读取 {path}", path = p.path), &e))?;
                let index = next_index;
                std::fs::write(files_dir.join(index.to_string()), &data)
                    .map_err(|e| snapshot_failed(&tr!("无法写入快照 {path}", path = p.path), &e))?;
                next_index += 1;
                entry.index = Some(index);
                entry.sha_before = Some(sha256_hex(&data));
                bytes += size;
            }
        }
        entries.push(entry);
    }
    let manifest = Manifest {
        id,
        kind: kind.to_string(),
        title,
        created_at: now_ms(),
        wc_path: wc.trim_end_matches(['/', '\\']).to_string(),
        base_rev,
        files: entries,
        update: None,
        bytes,
        undone: false,
        name: None,
        include_untracked: false,
        switch: None,
        merge: None,
        file_op: None,
        patch: None,
    };
    write_manifest(dir, &manifest)?;
    Ok(Capture { dir: dir.to_path_buf(), manifest })
}

/// Record what each file looks like after the operation.
fn record_after(env: &Env, wc: &str, manifest: &mut Manifest) {
    for entry in manifest.files.iter_mut().filter(|e| e.node == "file" && e.stored) {
        match file_state(&Path::new(wc).join(&entry.path), env.max_file_bytes) {
            None => {
                entry.sha_after = Some(ABSENT.to_string());
                entry.size_after = None;
            }
            Some((size, sha)) => {
                entry.sha_after = sha;
                entry.size_after = Some(size);
            }
        }
    }
}

/// The operation succeeded: record the after-state, apply `adjust` (title, update info; return
/// false to throw the snapshot away), save, then clean up old snapshots. Never fails the
/// operation; returns the snapshot id when it was kept.
pub fn finish(env: &Env, wc: &str, capture: Capture, adjust: impl FnOnce(&mut Manifest) -> bool) -> Option<String> {
    let Capture { dir, mut manifest } = capture;
    record_after(env, wc, &mut manifest);
    if !adjust(&mut manifest) {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    if write_manifest(&dir, &manifest).is_err() {
        // The stored content is still there; without the after-state the snapshot is usable
        // but cannot tell what changed later, which is the safe reading.
        return Some(manifest.id);
    }
    cleanup_for(&env.config_dir, wc);
    Some(manifest.id)
}

/// The operation failed. Keep the snapshot only if the operation had already changed something
/// it stored.
pub fn finish_failed(env: &Env, wc: &str, capture: Capture) -> Option<String> {
    let Capture { dir, mut manifest } = capture;
    record_after(env, wc, &mut manifest);
    let touched = manifest
        .files
        .iter()
        .any(|e| e.index.is_some() && (e.sha_after.as_deref() != e.sha_before.as_deref()));
    if touched && write_manifest(&dir, &manifest).is_ok() {
        return Some(manifest.id);
    }
    let _ = std::fs::remove_dir_all(&dir);
    None
}

pub fn abandon(capture: Capture) {
    let _ = std::fs::remove_dir_all(&capture.dir);
}
