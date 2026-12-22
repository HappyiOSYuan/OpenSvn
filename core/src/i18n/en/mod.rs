//! English messages, one file per area: `(Chinese key, English)`.

mod extras;
mod svn;

pub const TABLES: &[&[(&str, &str)]] = &[svn::TABLE, extras::TABLE];
