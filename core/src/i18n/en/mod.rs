//! English messages, one file per area: `(Chinese key, English)`.

mod access;
mod app;
mod extras;
mod extra_cmds;
mod files;
mod repo;
mod server;
mod snapshot;
mod svn;
mod svn_ops;

pub const TABLES: &[&[(&str, &str)]] = &[
    svn::TABLE,
    extras::TABLE,
    access::TABLE,
    app::TABLE,
    extra_cmds::TABLE,
    files::TABLE,
    repo::TABLE,
    server::TABLE,
    snapshot::TABLE,
    svn_ops::TABLE,
];
