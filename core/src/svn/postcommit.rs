// OpenSvn original code. What a commit's output says about the post-commit hook. svn reports a
// post-commit that exits non-zero as a warning after "Committed revision N." and still
// succeeds. Exit code 86 is OpenSvn's "success message" hook (`server::hook_message`).

use serde::Serialize;

pub const MESSAGE_EXIT_CODE: u32 = 86;

const UNTRANSLATABLE: &str = "[Error output could not be translated from the native locale to UTF-8.]";

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct PostCommit {
    /// The server's message for a successful commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_message: Option<String>,
    /// The post-commit hook failed (the commit is done): svn's warning as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_commit_warning: Option<String>,
}

fn exit_code(header: &str) -> Option<u32> {
    // i18n-ignore: svn output in a Chinese locale
    ["exit code ", "退出码 "].iter().find_map(|key| {
        let rest = &header[header.find(key)? + key.len()..];
        rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
    })
}

pub fn parse(output: &str) -> PostCommit {
    let mut lines = output.lines().skip_while(|l| !l.trim().starts_with("Committed revision "));
    lines.next();
    let mut rest = lines.skip_while(|l| !l.contains("post-commit"));
    let Some(header) = rest.next() else { return PostCommit::default() };
    let body = rest.collect::<Vec<_>>().join("\n").trim_end().to_string();
    if exit_code(header) != Some(MESSAGE_EXIT_CODE) {
        let warning = format!("{header}\n{body}").trim_end().to_string();
        return PostCommit { server_message: None, post_commit_warning: Some(warning) };
    }
    let message = if body == UNTRANSLATABLE {
        Some(tr!("服务器设置了提交成功信息，但 svnserve 不是在 UTF-8 语言环境下运行的，中文传不过来。"))
    } else {
        (!body.is_empty()).then_some(body)
    };
    PostCommit { server_message: message, post_commit_warning: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_86_is_a_message_and_other_codes_are_warnings() {
        let ok = "Committed revision 3.\n\nWarning: post-commit hook failed (exit code 86) with output:\n版本 3 已收到\n第二行\n\n";
        assert_eq!(parse(ok).server_message.as_deref(), Some("版本 3 已收到\n第二行"));
        assert_eq!(parse(ok).post_commit_warning, None);
        let bad = "Committed revision 3.\r\n\r\nWarning: post-commit hook failed (exit code 1) with output:\r\nmail server down\r\n";
        let p = parse(bad);
        assert_eq!(p.server_message, None);
        assert_eq!(
            p.post_commit_warning.as_deref(),
            Some("Warning: post-commit hook failed (exit code 1) with output:\nmail server down")
        );
        let none = "Committed revision 3.\n\nWarning: post-commit hook failed (exit code 255) with no output.\n";
        assert!(parse(none).post_commit_warning.is_some());
        assert_eq!(parse("Sending post-commit\nCommitted revision 3.\n"), PostCommit::default());
        let c_locale = format!("Committed revision 3.\n\nWarning: post-commit hook failed (exit code 86) with output:\n{UNTRANSLATABLE}\n");
        assert!(parse(&c_locale).server_message.unwrap().contains("UTF-8"));
    }
}
