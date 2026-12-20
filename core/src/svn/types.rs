// Adapted from OrcaSVN (MIT) src/main.rs data types.
// Copyright (c) 2026 VoidOrca. See THIRD_PARTY_NOTICES.md.

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SvnStatus {
    pub path: String,
    pub status: String,
    pub status_code: String,
    pub prop_status: String,
    pub locked: bool,
    pub history: bool,
    pub switched: bool,
    #[serde(default)]
    pub changelist: Option<String>,
    /// Helper files svn left next to a conflicted item (`.mine`, `.rN`, `.prej`...),
    /// paths relative to the same root as `path`.
    #[serde(default)]
    pub conflict_files: Vec<String>,
    /// The primary kind of conflict on this item: `tree`, `text` or `property`
    /// (that order of priority); None when it is not conflicted.
    #[serde(default)]
    pub conflict_kind: Option<String>,
    /// Every kind of conflict on this item, primary first. Empty when not conflicted.
    #[serde(default)]
    pub conflict_kinds: Vec<String>,
    /// Size in bytes of an untracked (`?`) or added (`A`) file; absent for directories and other items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// `file` or `dir`, read from the file system; absent when the path does not exist (missing, deleted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The path this item was moved from (an added item svn knows as a move target).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_from: Option<String>,
    /// The path this item was moved to (a deleted item svn knows as a move source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SvnLogEntry {
    pub revision: u64,
    pub author: String,
    pub date: String,
    pub message: String,
    pub changed_paths: Vec<SvnLogPath>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SvnLogPath {
    pub path: String,
    pub action: String,
    /// `file` or `dir` (empty when svn does not say).
    #[serde(default)]
    pub kind: String,
    /// Where this path was copied from (`copyfrom-path`), for a copy or a branch / tag creation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyfrom_path: Option<String>,
    /// The revision of the copy source (`copyfrom-rev`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyfrom_rev: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SvnInfo {
    pub path: String,
    pub url: String,
    pub repository_root: String,
    pub revision: u64,
    pub node_kind: String,
    pub schedule: String,
    /// The repository UUID (empty when svn did not report it).
    #[serde(default)]
    pub uuid: String,
    /// OpenSvn's own note that the working copy stays at this revision (set by `svn_update`
    /// with a revision; svn has no such state). Filled in by `svn_info`.
    #[serde(default)]
    pub pinned_revision: Option<u64>,
}
