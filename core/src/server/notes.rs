// OpenSvn original code. Short notes on accounts and repositories, kept on the node in
// `conf/opensvn-notes.json`, and the reading and writing of such JSON files.

use std::collections::BTreeMap;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::authz::CONF_LOCK;
use super::env::Env;
use super::node::NodeResult;
use super::timeutil::{stamp_local, unix_now};
use super::{repos, users};
use crate::svn::error::{CommandError, ErrorKind};

pub const NOTES_FILE: &str = "opensvn-notes.json";
pub const NOTE_MAX_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    User,
    Repo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct NotesFile {
    #[serde(default)]
    pub(crate) users: BTreeMap<String, String>,
    #[serde(default)]
    repos: BTreeMap<String, String>,
}

impl NotesFile {
    fn map(&mut self, kind: Kind) -> &mut BTreeMap<String, String> {
        match kind {
            Kind::User => &mut self.users,
            Kind::Repo => &mut self.repos,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Notes {
    pub users: BTreeMap<String, String>,
    pub repos: BTreeMap<String, String>,
    /// Set when the file cannot be understood; it is left as it is until the next save.
    pub warning: Option<String>,
}

/// The content of a JSON file, and whether it is there but cannot be understood.
pub(crate) fn read_json<T: DeserializeOwned + Default>(env: &Env, path: &Path) -> NodeResult<(T, bool)> {
    if !env.node.exists(path) {
        return Ok((T::default(), false));
    }
    Ok(match serde_json::from_str(&env.read_text(path)?) {
        Ok(value) => (value, false),
        Err(_) => (T::default(), true),
    })
}

/// Replace a JSON file in one step; a damaged one is copied aside first.
pub(crate) fn write_json<T: Serialize>(env: &Env, path: &Path, value: &T, damaged: bool) -> NodeResult<()> {
    env.node.mkdir_all(&env.conf_dir())?;
    if damaged {
        let mut copy = path.as_os_str().to_owned();
        copy.push(format!(".bad-{}", stamp_local(unix_now())));
        env.node.copy_file(path, Path::new(&copy))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| CommandError::other(e.to_string()))?;
    env.node.write_atomic(path, text.as_bytes())
}

fn shown(file: NotesFile, damaged: bool) -> Notes {
    Notes {
        users: file.users,
        repos: file.repos,
        warning: damaged.then(|| tr!("备注文件 conf/{NOTES_FILE} 已损坏，读不出内容。下次保存备注时会先把它另存一份。", NOTES_FILE)),
    }
}

pub(crate) fn path_of(env: &Env) -> std::path::PathBuf {
    env.conf_dir().join(NOTES_FILE)
}

pub fn get(env: &Env) -> NodeResult<Notes> {
    let (file, damaged) = read_json::<NotesFile>(env, &path_of(env))?;
    Ok(shown(file, damaged))
}

/// Trimmed, on one line.
pub(crate) fn clean(text: &str) -> String {
    text.trim().split(['\r', '\n']).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Set one note; an empty text removes it.
pub fn set(env: &Env, kind: Kind, name: &str, text: &str) -> NodeResult<Notes> {
    let text = clean(text);
    if text.chars().count() > NOTE_MAX_CHARS {
        return Err(CommandError::with_kind(ErrorKind::InvalidValue, tr!("备注最多 {NOTE_MAX_CHARS} 个字", NOTE_MAX_CHARS)));
    }
    let name = if text.is_empty() {
        name.to_string()
    } else {
        match kind {
            Kind::User => users::find_account(env, name)?.0,
            Kind::Repo => {
                repos::require_repo(env, name)?;
                name.to_string()
            }
        }
    };
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("备注锁已损坏")))?;
    let path = path_of(env);
    let (mut file, damaged) = read_json::<NotesFile>(env, &path)?;
    let map = file.map(kind);
    let changed = if text.is_empty() {
        map.remove(&name).is_some()
    } else {
        map.insert(name, text.clone()).as_ref() != Some(&text)
    };
    if !changed {
        return Ok(shown(file, damaged));
    }
    write_json(env, &path, &file, damaged)?;
    Ok(shown(file, false))
}

/// Drop the note of something that was deleted. A damaged file is left alone.
pub fn forget(env: &Env, kind: Kind, name: &str) -> NodeResult<()> {
    let _guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("备注锁已损坏")))?;
    let path = path_of(env);
    let (mut file, damaged) = read_json::<NotesFile>(env, &path)?;
    let map = file.map(kind);
    let before = map.len();
    map.retain(|k, _| match kind {
        Kind::User => !k.eq_ignore_ascii_case(name),
        Kind::Repo => k != name,
    });
    if !damaged && map.len() != before {
        write_json(env, &path, &file, false)?;
    }
    Ok(())
}
