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
    ($key:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {{
        // The borrowed values end with this statement, so a `tr!` can sit next to an `.await`.
        let text = $crate::i18n::translate(
            $key,
            &[$((stringify!($name), &$crate::tr!(@value $name $($value)?) as &dyn ::std::fmt::Display)),*],
        );
        text
    }};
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

    /// Every message of the tables renders in English: no Chinese, every placeholder filled.
    #[test]
    fn every_english_message_renders() {
        for (key, _) in en::TABLES.iter().flat_map(|t| t.iter()) {
            let names: Vec<&str> = key.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect();
            let params: Vec<(&str, &dyn Display)> = names.iter().map(|n| (*n, &2 as &dyn Display)).collect();
            let text = translate_in(Lang::En, key, &params);
            assert!(!text.chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}')), "{key}: {text}");
            for name in names {
                assert!(!text.contains(&format!("{{{name}}}")) && !text.contains(&format!("{{{name}|")), "{key}: {text}");
            }
        }
    }

    #[test]
    fn one_key_has_one_english() {
        let mut seen = HashMap::new();
        for (key, english) in en::TABLES.iter().flat_map(|t| t.iter()) {
            assert_eq!(*seen.entry(key).or_insert(english), english, "{key}");
        }
    }

    #[test]
    fn composed_messages_read_as_sentences() {
        let en = |key, params: &[(&str, &dyn Display)]| translate_in(Lang::En, key, params);
        let why = en("不能为空", &[]);
        assert_eq!(en("密码{why}", &[("why", &why)]), "The password cannot be empty");
        assert_eq!(en("名称无效：{why}", &[("why", &why)]), "Invalid name: cannot be empty");
        let verb = en("删除", &[]);
        assert_eq!(
            en("仓库 {repo} 正在导出或导入，不能{verb}。请等它完成或先取消。", &[("repo", &"demo"), ("verb", &verb)]),
            "Repository demo is being dumped or loaded, so you cannot delete it now. Wait for it to finish or cancel it first."
        );
        let rows = "有 {n} 行无效（第 {names} 行），没有导入任何账号";
        assert_eq!(en(rows, &[("n", &1), ("names", &"3")]), "1 row is invalid (row numbers: 3). No accounts were imported");
        assert_eq!(en(rows, &[("n", &2), ("names", &"3, 5")]), "2 rows are invalid (row numbers: 3, 5). No accounts were imported");
        assert_eq!(en("取消##ignore", &[]), "Remove");
        assert_eq!(translate_in(Lang::Zh, "取消##ignore", &[]), "取消");
    }
}
