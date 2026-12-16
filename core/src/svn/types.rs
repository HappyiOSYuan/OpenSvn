// Adapted from OrcaSVN (MIT) src/main.rs data types.
// Copyright (c) 2026 VoidOrca. See THIRD_PARTY_NOTICES.md.

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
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
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SvnInfo {
    pub path: String,
    pub url: String,
    pub repository_root: String,
    pub revision: u64,
    pub node_kind: String,
    pub schedule: String,
}
