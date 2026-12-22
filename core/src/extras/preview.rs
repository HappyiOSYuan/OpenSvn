// Quick look. OpenSvn original code.
//
// macOS: `qlmanage -p` shows the system's Quick Look panel for local files; a repository file is first
// exported to a temporary folder. Windows (and anything else): the frontend shows its own panel and
// asks `preview_file` for what to put in it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use super::image::{detect_format, mime_of};
use crate::svn::error::{CommandError, ErrorKind};

/// The text of a preview is cut here by default.
pub const DEFAULT_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickLookPlan {
    pub program: String,
    pub args: Vec<String>,
}

/// `qlmanage -p <files>`: each file is its own argument (absolute paths never start with `-`).
pub fn quick_look_plan(paths: &[String]) -> Result<QuickLookPlan, CommandError> {
    if paths.is_empty() {
        return Err(CommandError::other(tr!("没有要快速查看的文件")));
    }
    let mut args = vec!["-p".to_string()];
    for p in paths {
        if !Path::new(p).is_absolute() {
            return Err(CommandError::other(tr!("需要完整路径：{p}", p)));
        }
        args.push(p.clone());
    }
    Ok(QuickLookPlan { program: "qlmanage".into(), args })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct QuickLooked {
    pub count: usize,
}

/// Show the files in the system's Quick Look panel (macOS). The panel is not waited for.
pub fn quick_look(paths: Vec<String>) -> Result<QuickLooked, CommandError> {
    if std::env::consts::OS != "macos" {
        return Err(CommandError::other(tr!("这个系统没有系统快速查看，请使用应用内的预览面板")));
    }
    for p in &paths {
        if !Path::new(p).exists() {
            return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("文件不存在：{p}", p)));
        }
    }
    let plan = quick_look_plan(&paths)?;
    let mut child = std::process::Command::new(&plan.program)
        .args(&plan.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                CommandError::tool_not_found(tr!("没有找到 qlmanage，无法使用系统快速查看"))
            } else {
                CommandError::other(tr!("没能打开快速查看：{e}", e))
            }
        })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(QuickLooked { count: paths.len() })
}

// ---- repository files -----------------------------------------------------------------------

static SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("opensvn-ql-{}", std::process::id()))
}

/// A fresh folder for one exported file.
pub fn new_temp_dir() -> Result<PathBuf, CommandError> {
    let dir = temp_root().join(SEQ.fetch_add(1, Ordering::SeqCst).to_string());
    std::fs::create_dir_all(&dir).map_err(|e| CommandError::other(tr!("无法创建临时目录：{e}", e)))?;
    Ok(dir)
}

/// The file name to give an exported repository file (the last part of the address, decoded, nothing
/// that is a path separator).
pub fn export_name(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let last = last.split(['?', '#']).next().unwrap_or(last);
    let decoded = crate::svn::branches::percent_decode(last);
    let clean: String = decoded.chars().map(|c| if matches!(c, '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        tr!("文件")
    } else {
        clean
    }
}

pub fn cleanup_temp() {
    let _ = std::fs::remove_dir_all(temp_root());
}

/// Folders of earlier runs older than a day.
pub fn sweep_old_temp() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    let own = temp_root();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.strip_prefix("opensvn-ql-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 24 * 3600);
        if ours && old && path != own {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

// ---- what to show ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FilePreview {
    /// `text`, `image`, `pdf` or `other`.
    pub kind: String,
    pub path: String,
    pub name: String,
    pub size: u64,
    pub mime: Option<String>,
    /// `kind` is `text`: the beginning of the file (invalid UTF-8 becomes U+FFFD).
    pub text: Option<String>,
    /// The file is longer than the text shown.
    pub truncated: bool,
}

/// Is this (the beginning of a file) text? No NUL byte and mostly valid UTF-8.
pub fn looks_like_text(head: &[u8]) -> bool {
    if head.contains(&0) {
        return false;
    }
    match std::str::from_utf8(head) {
        Ok(_) => true,
        // A multi-byte character cut by the end of the sample is fine.
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 > head.len(),
    }
}

pub fn preview_file(path: &str, max_bytes: Option<usize>) -> Result<FilePreview, CommandError> {
    use std::io::Read;
    let p = Path::new(path);
    let meta = std::fs::metadata(p).map_err(|_| CommandError::with_kind(ErrorKind::NotFound, tr!("文件不存在：{path}", path)))?;
    if !meta.is_file() {
        return Err(CommandError::other(tr!("不是文件：{path}", path)));
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let limit = max_bytes.unwrap_or(DEFAULT_TEXT_BYTES).clamp(1024, MAX_TEXT_BYTES);
    let mut file = std::fs::File::open(p).map_err(|e| CommandError::other(tr!("无法读取：{e}", e)))?;
    let mut head = Vec::new();
    file.by_ref().take(limit as u64 + 4).read_to_end(&mut head).map_err(|e| CommandError::other(tr!("无法读取：{e}", e)))?;
    let format = detect_format(&head);
    let mut out = FilePreview { kind: "other".into(), path: path.to_string(), name: name.clone(), size: meta.len(), mime: None, text: None, truncated: false };
    if head.starts_with(b"%PDF") || name.to_ascii_lowercase().ends_with(".pdf") {
        out.kind = "pdf".into();
        out.mime = Some("application/pdf".into());
    } else if matches!(format, "png" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg") {
        out.kind = "image".into();
        out.mime = mime_of(format).map(str::to_string);
    } else if looks_like_text(&head[..head.len().min(8192)]) {
        let cut = head.len().min(limit);
        let mut end = cut;
        // Do not cut a character in two.
        while end > 0 && end < head.len() && (head[end] & 0xC0) == 0x80 {
            end -= 1;
        }
        out.kind = "text".into();
        out.truncated = meta.len() > end as u64;
        out.text = Some(String::from_utf8_lossy(&head[..end]).into_owned());
    }
    Ok(out)
}
