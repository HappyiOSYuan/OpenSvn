// Pre-commit checks: local rules only (no network, no AI). Pure functions that
// turn parsed diffs, file sizes and status entries into findings; the svn calls
// live in `operations::precommit_check`.

use std::collections::BTreeMap;

use serde::Serialize;

use super::diff::DiffFile;
use super::types::SvnStatus;

/// Files above this size (bytes) are reported by the `large` rule.
pub const PRECOMMIT_LARGE_FILE: u64 = 5 * 1024 * 1024;

const EXCERPT_MAX_CHARS: usize = 160;
const MASK: &str = "••••••••";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PrecommitReport {
    pub findings: Vec<PrecommitFinding>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PrecommitFinding {
    /// "secret" | "debug" | "large" | "unadded"
    pub kind: &'static str,
    pub file: String,
    pub line: Option<u32>,
    pub excerpt: Option<String>,
    pub rule: Option<String>,
    pub size: Option<u64>,
    pub sibling: Option<String>,
}

impl PrecommitFinding {
    fn blank(kind: &'static str, file: &str) -> Self {
        PrecommitFinding {
            kind,
            file: file.to_string(),
            line: None,
            excerpt: None,
            rule: None,
            size: None,
            sibling: None,
        }
    }
}

/// Forward slashes, no leading `./`.
pub fn normalize_path(path: &str) -> String {
    let p = path.replace('\\', "/");
    p.strip_prefix("./").unwrap_or(&p).to_string()
}

fn parent_dir(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rfind('.').map_or(String::new(), |i| name[i + 1..].to_ascii_lowercase())
}

// ---------------------------------------------------------------- debug rules

/// `(needle, rule)`; the first needle found in the line wins.
fn debug_contains(ext: &str) -> &'static [(&'static str, &'static str)] {
    match ext {
        "js" | "jsx" | "ts" | "tsx" | "vue" | "mjs" | "cjs" => &[
            ("console.log(", "console.log"),
            ("console.debug(", "console.debug"),
            ("console.trace(", "console.trace"),
        ],
        "java" | "kt" => &[
            ("System.out.println(", "System.out.println"),
            ("System.err.println(", "System.err.println"),
            ("System.out.print(", "System.out.print"),
            (".printStackTrace()", "printStackTrace"),
        ],
        "py" => &[("breakpoint()", "breakpoint()"), ("pdb.set_trace()", "pdb.set_trace()")],
        // `eprintln!(` contains `println!(`, so it must be tried first.
        "rs" => &[("dbg!(", "dbg!"), ("eprintln!(", "eprintln!"), ("println!(", "println!")],
        "php" => &[("var_dump(", "var_dump"), ("print_r(", "print_r")],
        "m" | "mm" => &[("NSLog(", "NSLog")],
        "go" => &[("fmt.Println(", "fmt.Println")],
        _ => &[],
    }
}

/// `(prefix, rule)`: the trimmed line must start with the prefix.
fn debug_starts(ext: &str) -> &'static [(&'static str, &'static str)] {
    match ext {
        "py" => &[("print(", "print")],
        "swift" => &[("print(", "print"), ("debugPrint(", "debugPrint")],
        _ => &[],
    }
}

fn is_comment_line(trimmed: &str) -> bool {
    ["//", "#", "*", "/*", "<!--", "--"].iter().any(|p| trimmed.starts_with(p))
}

fn debug_rule(ext: &str, line: &str) -> Option<&'static str> {
    let trimmed = line.trim();
    if is_comment_line(trimmed) {
        return None;
    }
    if matches!(ext, "js" | "jsx" | "ts" | "tsx" | "vue" | "mjs" | "cjs")
        && (trimmed == "debugger" || trimmed.starts_with("debugger;"))
    {
        return Some("debugger");
    }
    if let Some((_, rule)) = debug_contains(ext).iter().find(|(needle, _)| line.contains(needle)) {
        return Some(rule);
    }
    debug_starts(ext).iter().find(|(prefix, _)| trimmed.starts_with(prefix)).map(|(_, rule)| *rule)
}

// --------------------------------------------------------------- secret rules

/// A secret found in a line: the rule name and the byte range of the value to hide
/// (None when the line itself holds no secret value, e.g. a private-key header).
struct SecretHit {
    rule: String,
    value: Option<(usize, usize)>,
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn find_access_key(line: &str) -> Option<SecretHit> {
    let bytes = line.as_bytes();
    let mut from = 0;
    while let Some(i) = line[from..].find("AKIA") {
        let start = from + i;
        let end = start + 20;
        if end <= bytes.len()
            && bytes[start + 4..end].iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Some(SecretHit { rule: "AccessKey".into(), value: Some((start, end)) });
        }
        from = start + 4;
    }
    None
}

fn find_prefixed_token(line: &str) -> Option<SecretHit> {
    const PREFIXES: [&str; 6] = ["sk_live_", "rk_live_", "ghp_", "github_pat_", "xoxb-", "xoxp-"];
    let bytes = line.as_bytes();
    for prefix in PREFIXES {
        let mut from = 0;
        while let Some(i) = line[from..].find(prefix) {
            let start = from + i;
            let body = start + prefix.len();
            let mut end = body;
            while end < bytes.len() && is_token_char(bytes[end]) {
                end += 1;
            }
            if end - body >= 10 {
                return Some(SecretHit { rule: prefix.into(), value: Some((start, end)) });
            }
            from = body;
        }
    }
    None
}

const SECRET_KEYS: [&str; 10] = [
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "private_key",
    "client_secret",
];

fn is_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    if ["${", "$(", "%(", "<", "{{"].iter().any(|p| value.starts_with(p)) {
        return true;
    }
    if ["process.env", "getenv", "os.environ"].iter().any(|p| value.contains(p)) {
        return true;
    }
    let mut chars = value.chars();
    if let Some(first) = chars.next() {
        if chars.all(|c| c == first) {
            return true;
        }
    }
    ["changeme", "password", "xxxxxx", "******", "null", "none", "true", "false"].contains(&lower.as_str())
}

/// A hard-coded `key = value` / `key: value` where the key names a credential.
fn find_hardcoded_value(line: &str) -> Option<SecretHit> {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut best: Option<(usize, SecretHit)> = None;
    for key in SECRET_KEYS {
        let mut from = 0;
        while let Some(i) = lower[from..].find(key) {
            let key_start = from + i;
            let key_end = key_start + key.len();
            from = key_end;
            let mut j = key_end;
            let skip_ws = |j: &mut usize| {
                while *j < bytes.len() && (bytes[*j] == b' ' || bytes[*j] == b'\t') {
                    *j += 1;
                }
            };
            skip_ws(&mut j);
            if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                j += 1;
                skip_ws(&mut j);
            }
            if j >= bytes.len() || !(bytes[j] == b'=' || bytes[j] == b':') {
                continue;
            }
            j += 1;
            // `==` is a comparison, `:=` / `=>` are not plain assignments of a literal.
            if j < bytes.len() && (bytes[j] == b'=' || bytes[j] == b'>') {
                continue;
            }
            skip_ws(&mut j);
            let (value_start, value_end) = match bytes.get(j) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let start = j + 1;
                    let end = line[start..].find(q as char).map_or(line.len(), |k| start + k);
                    (start, end)
                }
                Some(_) => {
                    let end = line[j..]
                        .find(|c: char| c.is_whitespace() || c == ',' || c == ';')
                        .map_or(line.len(), |k| j + k);
                    (j, end)
                }
                None => continue,
            };
            let value = &line[value_start..value_end];
            if value.chars().count() < 6 || is_placeholder(value) {
                continue;
            }
            // Unquoted calls such as `password = readPassword()` hold no literal.
            if !matches!(bytes[j], b'"' | b'\'') && value.contains('(') {
                continue;
            }
            let mut name_start = key_start;
            while name_start > 0 && {
                let b = bytes[name_start - 1];
                b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-'
            } {
                name_start -= 1;
            }
            let hit = SecretHit { rule: line[name_start..key_end].to_string(), value: Some((value_start, value_end)) };
            if best.as_ref().is_none_or(|(pos, _)| key_start < *pos) {
                best = Some((key_start, hit));
            }
        }
    }
    best.map(|(_, hit)| hit)
}

fn secret_hit(line: &str) -> Option<SecretHit> {
    if line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----") {
        return Some(SecretHit { rule: "私钥".into(), value: None });
    }
    find_access_key(line).or_else(|| find_prefixed_token(line)).or_else(|| find_hardcoded_value(line))
}

fn mask_value(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let len = chars.len();
    if len <= 12 {
        let head: String = chars.iter().take(2).collect();
        format!("{head}{MASK}")
    } else {
        let head: String = chars.iter().take((len / 3).min(8)).collect();
        let tail: String = chars[len - 4..].iter().collect();
        format!("{head}{MASK}{tail}")
    }
}

fn make_excerpt(line: &str, hidden: Option<(usize, usize)>) -> String {
    let masked = match hidden {
        Some((start, end)) => format!("{}{}{}", &line[..start], mask_value(&line[start..end]), &line[end..]),
        None => line.to_string(),
    };
    let trimmed = masked.trim();
    if trimmed.chars().count() > EXCERPT_MAX_CHARS {
        let cut: String = trimmed.chars().take(EXCERPT_MAX_CHARS).collect();
        format!("{cut}…")
    } else {
        trimmed.to_string()
    }
}

/// Secret / debug findings for one file's diff. Only added lines are looked at.
/// `path` is the file's working-copy path; the caller skips binary and oversized files.
pub fn content_findings(path: &str, diff: &DiffFile) -> Vec<PrecommitFinding> {
    if diff.binary || diff.too_large.is_some() {
        return Vec::new();
    }
    let ext = extension(path);
    let mut out = Vec::new();
    for line in diff.hunks.iter().flat_map(|h| h.lines.iter()).filter(|l| l.kind == "add") {
        let text = line.text.as_str();
        if let Some(hit) = secret_hit(text) {
            let mut finding = PrecommitFinding::blank("secret", path);
            finding.line = line.new_no;
            finding.excerpt = Some(make_excerpt(text, hit.value));
            finding.rule = Some(hit.rule);
            out.push(finding);
        } else if let Some(rule) = debug_rule(&ext, text) {
            let mut finding = PrecommitFinding::blank("debug", path);
            finding.line = line.new_no;
            finding.excerpt = Some(make_excerpt(text, None));
            finding.rule = Some(rule.to_string());
            out.push(finding);
        }
    }
    out
}

// ------------------------------------------------------------ large / unadded

pub fn large_finding(path: &str, size: u64) -> Option<PrecommitFinding> {
    if size <= PRECOMMIT_LARGE_FILE {
        return None;
    }
    let mut finding = PrecommitFinding::blank("large", path);
    finding.size = Some(size);
    Some(finding)
}

/// Unversioned items that sit in the same directory as a file being committed.
/// `files` are the checked files (already without deleted ones and directories).
pub fn unadded_findings(files: &[String], statuses: &[SvnStatus]) -> Vec<PrecommitFinding> {
    let files: Vec<String> = files.iter().map(|f| normalize_path(f)).collect();
    let mut first_in_dir: BTreeMap<&str, &str> = BTreeMap::new();
    let mut sorted: Vec<&String> = files.iter().collect();
    sorted.sort();
    for file in sorted {
        first_in_dir.entry(parent_dir(file)).or_insert(file);
    }
    let tracked: Vec<String> = statuses
        .iter()
        .filter(|s| s.status_code != "unversioned")
        .map(|s| normalize_path(&s.path))
        .collect();
    let helpers: Vec<String> =
        statuses.iter().flat_map(|s| s.conflict_files.iter().map(|f| normalize_path(f))).collect();
    let mut out = Vec::new();
    for entry in statuses.iter().filter(|s| s.status_code == "unversioned") {
        let path = normalize_path(&entry.path);
        if files.contains(&path)
            || helpers.contains(&path)
            || tracked.iter().any(|t| is_helper_of(t, &path))
        {
            continue;
        }
        if let Some(sibling) = first_in_dir.get(parent_dir(&path)) {
            let mut finding = PrecommitFinding::blank("unadded", &path);
            finding.sibling = Some((*sibling).to_string());
            out.push(finding);
        }
    }
    out
}

fn is_helper_of(item: &str, candidate: &str) -> bool {
    super::operations::is_conflict_helper(item, candidate)
}

/// Order: secret, debug, large, unadded; then file, then line.
pub fn sort_findings(findings: &mut [PrecommitFinding]) {
    let rank = |kind: &str| match kind {
        "secret" => 0,
        "debug" => 1,
        "large" => 2,
        _ => 3,
    };
    findings.sort_by(|a, b| {
        rank(a.kind).cmp(&rank(b.kind)).then_with(|| a.file.cmp(&b.file)).then_with(|| a.line.cmp(&b.line))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svn::diff::{DiffLine, Hunk};

    fn diff_of(lines: &[(&'static str, &str)]) -> DiffFile {
        let mut file = DiffFile::empty("x");
        let mut n = 0;
        let lines = lines
            .iter()
            .map(|(kind, text)| {
                n += 1;
                DiffLine {
                    kind,
                    old_no: (*kind != "add").then_some(n),
                    new_no: (*kind != "del").then_some(n),
                    text: text.to_string(),
                    cr: false,
                }
            })
            .collect();
        file.hunks.push(Hunk { header: String::new(), old_start: 1, old_len: 0, new_start: 1, new_len: 0, lines });
        file
    }

    fn added(path: &str, text: &str) -> Vec<PrecommitFinding> {
        content_findings(path, &diff_of(&[("add", text)]))
    }

    fn rule_of(path: &str, text: &str) -> Option<String> {
        added(path, text).into_iter().next().and_then(|f| f.rule)
    }

    #[test]
    fn debug_rules_hit_and_miss_by_extension() {
        let cases: &[(&str, &str, &str)] = &[
            ("a.js", "  console.log(x)", "console.log"),
            ("a.TSX", "console.debug('a')", "console.debug"),
            ("a.vue", "console.trace()", "console.trace"),
            ("a.ts", "debugger", "debugger"),
            ("a.mjs", "  debugger;", "debugger"),
            ("A.java", "System.out.println(\"x\");", "System.out.println"),
            ("A.java", "System.err.println(e);", "System.err.println"),
            ("A.kt", "System.out.print(1)", "System.out.print"),
            ("A.java", "e.printStackTrace();", "printStackTrace"),
            ("a.py", "    print(x)", "print"),
            ("a.py", "breakpoint()", "breakpoint()"),
            ("a.py", "import pdb; pdb.set_trace()", "pdb.set_trace()"),
            ("a.rs", "let v = dbg!(x);", "dbg!"),
            ("a.rs", "println!(\"x\");", "println!"),
            ("a.rs", "eprintln!(\"x\");", "eprintln!"),
            ("a.php", "var_dump($x);", "var_dump"),
            ("a.php", "print_r($x);", "print_r"),
            ("a.swift", "print(x)", "print"),
            ("a.swift", "debugPrint(x)", "debugPrint"),
            ("a.m", "NSLog(@\"x\");", "NSLog"),
            ("a.mm", "NSLog(@\"x\");", "NSLog"),
            ("a.go", "fmt.Println(x)", "fmt.Println"),
        ];
        for (file, text, rule) in cases {
            assert_eq!(rule_of(file, text).as_deref(), Some(*rule), "{file}: {text}");
            assert_eq!(added(file, text)[0].kind, "debug");
        }
        // Misses: wrong language, no call, comment lines, print only at line start.
        for (file, text) in [
            ("a.java", "console.log(x)"),
            ("a.js", "print(x)"),
            ("a.js", "// console.log(x)"),
            ("a.js", "* console.log(x)"),
            ("a.js", "/* console.log(x) */"),
            ("a.py", "# print(x)"),
            ("a.py", "x = foo(print(1))"),
            ("a.swift", "let s = print(1)"),
            ("a.html", "<!-- console.log(1) -->"),
            ("a.sql", "-- breakpoint()"),
            ("a.txt", "console.log(x)"),
            ("a.js", "const debuggerOn = 1"),
            ("a.rs", "// dbg!(x)"),
            ("noext", "console.log(x)"),
        ] {
            assert!(added(file, text).is_empty(), "{file}: {text}");
        }
    }

    #[test]
    fn secrets_are_found_and_masked() {
        let key = &["AKIA", "IOSFODNN7EXAMPLE"].concat();
        let f = &added("a.txt", &format!("aws = {key}"))[0];
        assert_eq!((f.kind, f.rule.as_deref()), ("secret", Some("AccessKey")));
        assert!(!f.excerpt.as_ref().unwrap().contains(key));
        assert_eq!(f.excerpt.as_deref(), Some("aws = AKIAIO••••••••MPLE"));

        let pem = &added("k.pem", "-----BEGIN RSA PRIVATE KEY-----")[0];
        assert_eq!(pem.rule.as_deref(), Some("私钥"));
        assert_eq!(pem.excerpt.as_deref(), Some("-----BEGIN RSA PRIVATE KEY-----"));

        let token = &["sk_", "live_", "51HxyzABCDEF1234567890"].concat();
        for text in [
            token.to_string(),
            ["ghp_", "abcdefghijklmnop1234"].concat(),
            ["github_", "pat_11ABCDEFG0abcdefghij"].concat(),
            ["xox", "b-1234567890-abcdefghij"].concat(),
            ["xox", "p-1234567890-abcdefghij"].concat(),
            ["rk_", "live_", "abcdefghijklmnop"].concat(),
        ] {
            let found = &added("a.env", &text)[0];
            assert_eq!(found.kind, "secret", "{text}");
            assert!(!found.excerpt.as_ref().unwrap().contains(&text), "{text}");
        }
        assert_eq!(added("a.env", token)[0].rule.as_deref(), Some("sk_live_"));
        assert!(added("a.txt", "ghp_short").is_empty());
        assert!(added("a.txt", "AKIAshort").is_empty());

        let found = &added("a.properties", &["gateway.secret=sk_", "live_", "0123456789abcdefXYZ9"].concat())[0];
        assert_eq!(found.rule.as_deref(), Some("sk_live_"));

        let found = &added("a.properties", "db.password = hunter2hunter2")[0];
        assert_eq!(found.rule.as_deref(), Some("db.password"));
        assert_eq!(found.excerpt.as_deref(), Some("db.password = hunt\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}ter2"));

        let found = &added("a.json", r#"  "api_key": "abcdef1234","#)[0];
        assert_eq!(found.rule.as_deref(), Some("api_key"));
        assert_eq!(found.excerpt.as_deref(), Some("\"api_key\": \"ab\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\","));
        for text in ["client_secret: 'abcdefghij'", "my-token = abcdefg", "PWD=abcdef", "apikey=abcdefg", "passwd: abcdefg"] {
            assert_eq!(added("a.yml", text)[0].kind, "secret", "{text}");
        }
        // Comments are still checked for secrets.
        assert_eq!(added("a.js", "// password = 'hunter2hunter2'")[0].kind, "secret");
    }

    #[test]
    fn placeholders_and_short_values_are_not_secrets() {
        for text in [
            "db_password=${DB_PASSWORD}",
            "token: process.env.TOKEN",
            "password = changeme",
            "password = \"CHANGEME\"",
            "secret=$(cat /run/secret)",
            "password=%(pw)s",
            "token = <your token>",
            "password: {{ vault_pw }}",
            "password = os.environ['PW']",
            "String secret = System.getenv(\"S\");",
            "password=aaaaaaaa",
            "password=******",
            "token=false",
            "token = null",
            "password = abc",
            "password == \"abcdefgh\"",
            "password = readPassword();",
            "tokens: abcdefgh",
            "password",
        ] {
            assert!(added("a.txt", text).is_empty(), "{text}");
        }
    }

    #[test]
    fn only_added_lines_are_checked() {
        let diff = diff_of(&[
            ("ctx", "console.log(1)"),
            ("del", "console.log(2)"),
            ("add", "ok"),
            ("add", "console.log(3)"),
        ]);
        let found = content_findings("a.js", &diff);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, Some(4));
    }

    #[test]
    fn binary_and_oversized_diffs_are_skipped() {
        let mut diff = diff_of(&[("add", "console.log(1)")]);
        diff.binary = true;
        assert!(content_findings("a.js", &diff).is_empty());
        diff.binary = false;
        diff.too_large = Some(3 * 1024 * 1024);
        assert!(content_findings("a.js", &diff).is_empty());
    }

    #[test]
    fn excerpt_is_trimmed_and_truncated() {
        let long = format!("  console.log({})  ", "x".repeat(300));
        let excerpt = added("a.js", &long)[0].excerpt.clone().unwrap();
        assert_eq!(excerpt.chars().count(), 161);
        assert!(excerpt.starts_with("console.log(") && excerpt.ends_with('\u{2026}'));
    }

    #[test]
    fn large_files_use_the_threshold() {
        assert!(large_finding("a.bin", PRECOMMIT_LARGE_FILE).is_none());
        assert_eq!(large_finding("a.bin", PRECOMMIT_LARGE_FILE + 1).unwrap().size, Some(PRECOMMIT_LARGE_FILE + 1));
    }

    fn status(path: &str, code: &str) -> SvnStatus {
        SvnStatus {
            path: path.into(),
            status: code.into(),
            status_code: code.into(),
            prop_status: "none".into(),
            locked: false,
            history: false,
            switched: false,
            changelist: None,
            conflict_files: Vec::new(),
            conflict_kind: None,
            conflict_kinds: Vec::new(),
            size: None,
            kind: None,
            moved_from: None,
            moved_to: None,
        }
    }

    #[test]
    fn unadded_matches_the_directory_of_a_committed_file() {
        let files = vec!["src/b.java".to_string(), "src/a.java".to_string(), "top.txt".to_string()];
        let statuses = vec![
            status("src/a.java", "modified"),
            status("src/New.java", "unversioned"),
            status("src/sub", "unversioned"),
            status("other/x.txt", "unversioned"),
            status("src/b.java.mine", "unversioned"),
            status("src/b.java.r12", "unversioned"),
            status("src/b.java", "conflicted"),
            status("readme.md", "unversioned"),
            status("top.txt", "unversioned"),
        ];
        let found = unadded_findings(&files, &statuses);
        let got: Vec<(&str, &str)> = found.iter().map(|f| (f.file.as_str(), f.sibling.as_deref().unwrap())).collect();
        assert_eq!(got, vec![("src/New.java", "src/a.java"), ("src/sub", "src/a.java"), ("readme.md", "top.txt")]);
    }

    #[test]
    fn findings_are_sorted_by_kind_file_line() {
        let mk = |kind, file: &str, line| {
            let mut f = PrecommitFinding::blank(kind, file);
            f.line = line;
            f
        };
        let mut all = vec![
            mk("unadded", "a", None),
            mk("large", "a", None),
            mk("debug", "a", Some(1)),
            mk("secret", "b", Some(1)),
            mk("secret", "a", Some(9)),
            mk("secret", "a", Some(2)),
        ];
        sort_findings(&mut all);
        let got: Vec<_> = all.iter().map(|f| (f.kind, f.file.as_str(), f.line)).collect();
        assert_eq!(
            got,
            vec![
                ("secret", "a", Some(2)),
                ("secret", "a", Some(9)),
                ("secret", "b", Some(1)),
                ("debug", "a", Some(1)),
                ("large", "a", None),
                ("unadded", "a", None),
            ]
        );
    }

    #[test]
    fn mask_keeps_head_and_tail_by_length() {
        assert_eq!(mask_value("abcdefghij"), "ab\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}");
        let m = mask_value("abcdefghijklmnopqrstuvwxyz");
        assert_eq!(m, "abcdefgh\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}wxyz");
    }
}
