//! Messages shown to the user, in Chinese or English (docs/I18N.md). The key is the Chinese text:
//! `tr!("没有这份备份")`, `tr!("端口 {port} 被占用", port = p)`. The language is one setting for the
//! whole process: `--lang` at start, then the `set_lang` request.
//! Text written to the server or to disk (scripts, scheduled tasks, hooks) does not go through here.

use std::collections::HashMap;
use std::fmt::{Display, Write as _};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

mod en;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

/// Chinese until told otherwise, which is also what the tests run in.
static LANG: AtomicU8 = AtomicU8::new(0);

/// `"en"` is English; everything else is Chinese.
pub fn set_lang(code: &str) {
    LANG.store(u8::from(code == "en"), Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Zh
    }
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| en::TABLES.iter().flat_map(|t| t.iter().copied()).collect())
}

/// `{name}` is replaced by the value, `{name|one|many}` picks a word by it. Anything else stays.
fn fill(text: &str, params: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else { break };
        let mut parts = rest[1..close].split('|');
        let name = parts.next().unwrap_or_default();
        match params.iter().find(|(n, _)| *n == name) {
            Some((_, value)) => match (parts.next(), parts.next()) {
                (Some(one), Some(many)) => out.push_str(if value.to_string() == "1" { one } else { many }),
                _ => {
                    let _ = write!(out, "{value}");
                }
            },
            None => {
                out.push('{');
                rest = &rest[1..];
                continue;
            }
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `translate` for a given language. A `##context` suffix of the key is never shown.
pub fn translate_in(lang: Lang, key: &str, params: &[(&str, &dyn Display)]) -> String {
    let chinese = key.split("##").next().unwrap_or(key);
    let text = match lang {
        Lang::Zh => chinese,
        Lang::En => table().get(key).copied().unwrap_or(chinese),
    };
    fill(text, params)
}

/// Used by `tr!`.
pub fn translate(key: &str, params: &[(&str, &dyn Display)]) -> String {
    translate_in(lang(), key, params)
}

/// 「甲、乙」 or "a, b".
pub fn list<S: AsRef<str>>(items: &[S]) -> String {
    let mark = match lang() {
        // i18n-ignore: the Chinese list mark itself
        Lang::Zh => "、",
        Lang::En => ", ",
    };
    items.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(mark)
}

#[macro_export]
macro_rules! tr {
    (@value $name:ident) => {
        $name
    };
    (@value $name:ident $value:expr) => {
        $value
    };
    ($key:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::i18n::translate(
            $key,
            &[$((stringify!($name), &$crate::tr!(@value $name $($value)?) as &dyn ::std::fmt::Display)),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_is_the_key_without_its_context() {
        assert_eq!(translate_in(Lang::Zh, "端口 {port} 被占用", &[("port", &3690)]), "端口 3690 被占用");
        assert_eq!(translate_in(Lang::Zh, "关##switch", &[]), "关");
        let port = 80;
        assert_eq!(crate::tr!("端口 {port} 被占用", port), "端口 80 被占用");
        assert_eq!(crate::tr!("端口 {port} 被占用", port = port + 1), "端口 81 被占用");
    }

    #[test]
    fn placeholders_and_plurals() {
        assert_eq!(fill("{n} {n|file|files}", &[("n", &1)]), "1 file");
        assert_eq!(fill("{n} {n|file|files}", &[("n", &2)]), "2 files");
        assert_eq!(fill("{a} {b} {", &[("a", &"{b}")]), "{b} {b} {");
    }

    #[test]
    fn english_comes_from_the_table() {
        assert_eq!(translate_in(Lang::En, "操作已取消", &[]), "Operation cancelled");
        assert_eq!(translate_in(Lang::En, "这句没有英文", &[]), "这句没有英文");
    }
}
