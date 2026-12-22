// Issue tracker links in commit messages: the `bugtraq:*` properties of a working copy (the same
// ones TortoiseSVN reads), a rule typed in by hand for working copies that have none, and the
// matching of a message against a rule. OpenSvn original code.
//
// The properties are read with `svn proplist` on the folder and each parent up to the working
// copy root. Nothing here changes the repository or the working copy.

use std::collections::BTreeMap;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::{execute_svn, SvnError};

pub const PROP_URL: &str = "bugtraq:url";
pub const PROP_LOGREGEX: &str = "bugtraq:logregex";
pub const PROP_MESSAGE: &str = "bugtraq:message";
pub const PROP_WARN: &str = "bugtraq:warnifnoissue";

/// What the rule needs to link an issue: where the link goes and how a number is found.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BugtraqRule {
    /// The address with `%BUGID%` where the issue number goes.
    pub url: String,
    /// One regex (finds the number; the first group is the number when there is one) or two
    /// (the first finds the phrase, the second finds the numbers inside it).
    pub logregex: Vec<String>,
    /// `bugtraq:message`: the line the issue number is written on, with `%BUGID%`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// A commit without an issue number should be confirmed once.
    #[serde(default)]
    pub warn_if_no_issue: bool,
}

/// A rule typed in on this computer, as the dialog describes it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManualRule {
    /// `hash` (`#123`), `bracket` (`[123]`), `prefix` (`ABC-123`) or `custom`.
    pub format: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub regex: Option<String>,
    pub url: String,
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidValue, message)
}

fn build_regex(pattern: &str) -> Result<Regex, CommandError> {
    RegexBuilder::new(pattern)
        .multi_line(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| invalid(tr!("正则写得不对：{value}", value = first_line(&e.to_string()))))
}

fn first_line(text: &str) -> String {
    text.lines().rev().find(|l| l.trim_start().starts_with("error:")).map(|l| l.trim_start().trim_start_matches("error:").trim().to_string()).unwrap_or_else(|| text.lines().next().unwrap_or("").to_string())
}

/// The rule a manual setting stands for. Checks the regex and the address.
pub fn manual_to_rule(manual: &ManualRule) -> Result<BugtraqRule, CommandError> {
    if !manual.url.contains("%BUGID%") {
        return Err(invalid(tr!("地址里要有 %BUGID%，用来放问题单号")));
    }
    let regex = match manual.format.as_str() {
        "hash" => r"#(\d+)\b".to_string(),
        "bracket" => r"\[(\d+)\]".to_string(),
        "prefix" => {
            let prefix = manual.prefix.as_deref().map(str::trim).unwrap_or("");
            if prefix.is_empty() {
                return Err(invalid(tr!("要填前缀")));
            }
            format!(r"\b({}-\d+)\b", regex::escape(&prefix.to_uppercase()))
        }
        "custom" => {
            let text = manual.regex.as_deref().map(str::trim).unwrap_or("");
            if text.is_empty() {
                return Err(invalid(tr!("要填正则")));
            }
            text.to_string()
        }
        other => return Err(invalid(tr!("不认识的格式：{other}", other))),
    };
    build_regex(&regex)?;
    Ok(BugtraqRule { url: manual.url.trim().to_string(), logregex: vec![regex], message: None, warn_if_no_issue: false })
}

// ---- reading the properties --------------------------------------------------------------------

/// `name -> value` of the `bugtraq:*` properties in `svn proplist -v --xml` output (the first
/// target of it).
pub fn parse_proplist(xml: &str) -> BTreeMap<String, String> {
    let mut reader = Reader::from_str(xml);
    let mut props = BTreeMap::new();
    let mut name: Option<String> = None;
    let mut value = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"property" => {
                name = e.attributes().flatten().find(|a| a.key.as_ref() == b"name").and_then(|a| a.unescape_value().ok()).map(|v| v.into_owned());
                value.clear();
            }
            Ok(Event::Text(t)) if name.is_some() => value.push_str(&t.unescape().unwrap_or_default()),
            Ok(Event::CData(c)) if name.is_some() => value.push_str(&String::from_utf8_lossy(&c)),
            Ok(Event::End(e)) if e.name().as_ref() == b"property" => {
                if let Some(n) = name.take() {
                    if n.starts_with("bugtraq:") {
                        props.insert(n, std::mem::take(&mut value));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    props
}

/// The rule the properties of one folder describe; None when it has no `bugtraq:url`.
pub fn rule_from_props(props: &BTreeMap<String, String>) -> Option<BugtraqRule> {
    let url = props.get(PROP_URL)?.trim().to_string();
    if url.is_empty() {
        return None;
    }
    let logregex: Vec<String> = props.get(PROP_LOGREGEX).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).take(2).map(str::to_string).collect()).unwrap_or_default();
    let message = props.get(PROP_MESSAGE).map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    let warn = props.get(PROP_WARN).is_some_and(|v| v.trim().eq_ignore_ascii_case("true") || v.trim().eq_ignore_ascii_case("yes"));
    if logregex.is_empty() && message.is_none() {
        return None;
    }
    Some(BugtraqRule { url, logregex, message, warn_if_no_issue: warn })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoRule {
    #[serde(flatten)]
    pub rule: BugtraqRule,
    /// The folder the properties are set on, relative to the working copy (`.` for its root).
    pub set_on: String,
}

/// The working copy root above `path`.
fn wc_root(path: &Path) -> std::path::PathBuf {
    super::wcformat::wc_root_of(path).unwrap_or_else(|| path.to_path_buf())
}

/// Look for the rule on `path` and each folder above it up to the working copy root; the nearest
/// folder that has one wins.
pub async fn read_repo_rule(path: &str) -> Result<Option<RepoRule>, SvnError> {
    let start = Path::new(path);
    let root = wc_root(start);
    let mut dir = Some(start);
    while let Some(current) = dir {
        let text = current.to_string_lossy().into_owned();
        let xml = execute_svn(&["proplist", "-v", "--xml", "--", &text], None).await?;
        if let Some(rule) = rule_from_props(&parse_proplist(&xml)) {
            let set_on = current.strip_prefix(&root).ok().map(|p| p.to_string_lossy().replace('\\', "/")).filter(|p| !p.is_empty()).unwrap_or_else(|| ".".to_string());
            return Ok(Some(RepoRule { rule, set_on }));
        }
        if current == root {
            break;
        }
        dir = current.parent();
    }
    Ok(None)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RulesResult {
    /// `repo`, `manual` or `none`: where the rule that is used comes from.
    pub source: &'static str,
    /// The rule in use (the repository's wins over the manual one).
    pub rule: Option<BugtraqRule>,
    pub repo: Option<RepoRule>,
    pub manual: Option<ManualRule>,
    /// Why the rule in use cannot match (a regex this program cannot compile).
    pub error: Option<String>,
}

pub fn resolve(repo: Option<RepoRule>, manual: Option<ManualRule>) -> RulesResult {
    let (source, rule) = match (&repo, &manual) {
        (Some(r), _) => ("repo", Some(r.rule.clone())),
        (None, Some(m)) => ("manual", manual_to_rule(m).ok()),
        _ => ("none", None),
    };
    let error = rule.as_ref().and_then(|r| compile(r).err()).map(|e| e.message);
    RulesResult { source, rule, repo, manual, error }
}

// ---- matching -----------------------------------------------------------------------------------

/// One issue number found in a message. `start` / `end` count UTF-16 code units (what JavaScript
/// string indexes use); `byte_start` / `byte_end` are UTF-8 byte offsets.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BugtraqMatch {
    pub start: usize,
    pub end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    /// The text that is the link.
    pub text: String,
    /// The issue number (the first group of the regex when there is one).
    pub id: String,
    /// The address with the number put in.
    pub url: String,
}

struct Compiled {
    first: Regex,
    second: Option<Regex>,
}

fn message_regex(message: &str) -> String {
    let parts: Vec<String> = message.split("%BUGID%").map(regex::escape).collect();
    parts.join(r"(\d+)")
}

fn compile(rule: &BugtraqRule) -> Result<Compiled, CommandError> {
    let mut patterns: Vec<String> = rule.logregex.clone();
    if patterns.is_empty() {
        match &rule.message {
            Some(m) if m.contains("%BUGID%") => patterns.push(message_regex(m)),
            _ => return Err(invalid(tr!("规则里没有可用的正则"))),
        }
    }
    let first = build_regex(&patterns[0])?;
    let second = patterns.get(1).map(|p| build_regex(p)).transpose()?;
    Ok(Compiled { first, second })
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// A rule with its regexes checked: `invalid_value` when one does not compile. For the rule dialog.
pub fn validate(rule: &BugtraqRule) -> Result<(), CommandError> {
    if !rule.url.contains("%BUGID%") {
        return Err(invalid(tr!("地址里要有 %BUGID%，用来放问题单号")));
    }
    compile(rule).map(|_| ())
}

/// Find the issue numbers of `text`: with one regex its matches (the first group is the number
/// when there is one, and the link covers the whole match); with two, the second regex is run
/// inside each match of the first and finds the numbers.
pub fn find_matches(text: &str, rule: &BugtraqRule) -> Result<Vec<BugtraqMatch>, CommandError> {
    let compiled = compile(rule)?;
    let mut found = Vec::new();
    let mut push = |range: std::ops::Range<usize>, id: &str| {
        let url = rule.url.replace("%BUGID%", id);
        found.push(BugtraqMatch {
            start: utf16_len(&text[..range.start]),
            end: utf16_len(&text[..range.end]),
            byte_start: range.start,
            byte_end: range.end,
            text: text[range.clone()].to_string(),
            id: id.to_string(),
            url,
        });
    };
    for outer in compiled.first.captures_iter(text) {
        let whole = outer.get(0).expect("group 0");
        if whole.range().is_empty() {
            continue;
        }
        match &compiled.second {
            Some(second) => {
                let base = whole.start();
                for inner in second.captures_iter(whole.as_str()) {
                    let hit = inner.get(0).expect("group 0");
                    if hit.range().is_empty() {
                        continue;
                    }
                    let id = inner.get(1).map(|g| g.as_str()).unwrap_or(hit.as_str());
                    push(base + hit.start()..base + hit.end(), id);
                }
            }
            None => {
                let id = outer.get(1).map(|g| g.as_str()).unwrap_or(whole.as_str());
                push(whole.range(), id);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(regexes: &[&str], url: &str) -> BugtraqRule {
        BugtraqRule { url: url.into(), logregex: regexes.iter().map(|r| r.to_string()).collect(), message: None, warn_if_no_issue: false }
    }

    #[test]
    fn one_regex_with_a_group_names_the_number() {
        let r = rule(&[r"\b(OPS-\d+)\b"], "https://jira.example.cn/browse/%BUGID%");
        let hits = find_matches("修复 OPS-2311 和 OPS-9", &r).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "OPS-2311");
        assert_eq!(hits[0].url, "https://jira.example.cn/browse/OPS-2311");
        // UTF-16 offsets: "修复 " is 3 units, though 7 bytes.
        assert_eq!((hits[0].start, hits[0].end), (3, 11));
        assert_eq!((hits[0].byte_start, hits[0].byte_end), (7, 15));
        assert_eq!(hits[0].text, "OPS-2311");
        assert_eq!(hits[1].id, "OPS-9");
    }

    #[test]
    fn one_regex_without_a_group_uses_the_whole_match() {
        let r = rule(&[r"#\d+"], "https://t/%BUGID%");
        let hits = find_matches("see #12", &r).unwrap();
        assert_eq!(hits[0].id, "#12");
        assert_eq!((hits[0].start, hits[0].end), (4, 7));
    }

    #[test]
    fn two_regexes_find_the_numbers_inside_the_phrase() {
        // TortoiseSVN's own example: "Issue #12, #34" / "Issue #12" ... numbers inside the phrase.
        let r = rule(&[r"[Ii]ssues? #?\d+(?:(?:, | and )#?\d+)*", r"\d+"], "https://t/?id=%BUGID%");
        let hits = find_matches("Fixes Issues #12, #34 and 56; not 78", &r).unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, ["12", "34", "56"]);
        assert_eq!(hits[1].url, "https://t/?id=34");
        assert_eq!(&"Fixes Issues #12, #34 and 56; not 78"[hits[2].byte_start..hits[2].byte_end], "56");
    }

    #[test]
    fn a_message_format_stands_in_for_a_regex() {
        let r = BugtraqRule { url: "https://t/%BUGID%".into(), logregex: vec![], message: Some("Bug-ID: %BUGID%".into()), warn_if_no_issue: false };
        let hits = find_matches("subject\n\nBug-ID: 4711", &r).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "4711");
        assert_eq!(hits[0].text, "Bug-ID: 4711");
    }

    #[test]
    fn a_regex_that_does_not_compile_is_invalid_value() {
        let r = rule(&["(OPS-\\d+"], "https://t/%BUGID%");
        let error = find_matches("x", &r).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidValue);
        assert!(error.message.starts_with("正则写得不对"), "{}", error.message);
        assert_eq!(validate(&rule(&["a"], "https://t/")).unwrap_err().kind, ErrorKind::InvalidValue);
        assert_eq!(find_matches("x", &BugtraqRule::default()).unwrap_err().kind, ErrorKind::InvalidValue);
    }

    #[test]
    fn manual_rules_make_regexes() {
        let url = "https://t/%BUGID%";
        let prefix = manual_to_rule(&ManualRule { format: "prefix".into(), prefix: Some("ops".into()), regex: None, url: url.into() }).unwrap();
        assert_eq!(find_matches("OPS-1 x", &prefix).unwrap()[0].id, "OPS-1");
        let hash = manual_to_rule(&ManualRule { format: "hash".into(), prefix: None, regex: None, url: url.into() }).unwrap();
        let hit = &find_matches("fix #77.", &hash).unwrap()[0];
        assert_eq!((hit.id.as_str(), hit.text.as_str()), ("77", "#77"));
        let bracket = manual_to_rule(&ManualRule { format: "bracket".into(), prefix: None, regex: None, url: url.into() }).unwrap();
        assert_eq!(find_matches("[5] y", &bracket).unwrap()[0].id, "5");
        for bad in [
            ManualRule { format: "prefix".into(), prefix: Some(" ".into()), regex: None, url: url.into() },
            ManualRule { format: "custom".into(), prefix: None, regex: Some("(".into()), url: url.into() },
            ManualRule { format: "hash".into(), prefix: None, regex: None, url: "https://t/".into() },
            ManualRule { format: "wiki".into(), prefix: None, regex: None, url: url.into() },
        ] {
            assert_eq!(manual_to_rule(&bad).unwrap_err().kind, ErrorKind::InvalidValue);
        }
    }

    #[test]
    fn properties_become_a_rule() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<properties>
<target path="/w/wc/trunk">
<property name="bugtraq:logregex">\b(OPS-\d+)\b
\d+</property>
<property name="bugtraq:url">https://jira.example.cn/browse/%BUGID%</property>
<property name="bugtraq:warnifnoissue">true</property>
<property name="svn:ignore">x</property>
</target>
</properties>"#;
        let props = parse_proplist(xml);
        assert_eq!(props.len(), 3);
        let rule = rule_from_props(&props).unwrap();
        assert_eq!(rule.url, "https://jira.example.cn/browse/%BUGID%");
        assert_eq!(rule.logregex, [r"\b(OPS-\d+)\b", r"\d+"]);
        assert!(rule.warn_if_no_issue);
        // No url, or neither regex nor message: no rule.
        assert!(rule_from_props(&BTreeMap::from([(PROP_LOGREGEX.to_string(), "x".to_string())])).is_none());
        assert!(rule_from_props(&BTreeMap::from([(PROP_URL.to_string(), "u".to_string())])).is_none());
    }

    #[test]
    fn the_repository_rule_wins_over_the_manual_one() {
        let repo = RepoRule { rule: rule(&[r"(R-\d+)"], "https://r/%BUGID%"), set_on: "trunk".into() };
        let manual = ManualRule { format: "hash".into(), prefix: None, regex: None, url: "https://m/%BUGID%".into() };
        let both = resolve(Some(repo.clone()), Some(manual.clone()));
        assert_eq!((both.source, both.rule.as_ref().unwrap().url.as_str()), ("repo", "https://r/%BUGID%"));
        assert_eq!(resolve(None, Some(manual)).source, "manual");
        assert_eq!(resolve(None, None).source, "none");
        let broken = resolve(Some(RepoRule { rule: rule(&["(("], "https://r/%BUGID%"), set_on: ".".into() }), None);
        assert!(broken.error.is_some());
    }
}
