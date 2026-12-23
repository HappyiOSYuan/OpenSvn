// The scripts a new hook starts with: they say when they run and what they get, and let
// everything through. They are written to the server, so they do not follow the interface
// language.

// i18n-ignore-start: script text written into the repository's hooks folder, not shown by OpenSvn
/// The script for `hook` (`\n` line endings) on a node of `platform`.
pub fn script(platform: &str, hook: &str) -> String {
    let (when, args, refusal) = describe(hook);
    if platform == "windows" {
        return windows(hook, when, args, refusal);
    }
    let mut text = format!("#!/bin/sh\n# {hook}：{when}\n# 参数：{args}\n# {refusal}\n");
    if hook == "pre-revprop-change" {
        text.push_str(
            "# 默认只允许修改提交说明（svn:log）：作者、日期等历史属性改掉后无法找回。\n\
if [ \"$4\" = \"svn:log\" ]; then\n  case \"$5\" in M|A) exit 0 ;; esac\nfi\n\
echo \"这个仓库只允许修改提交说明（svn:log），不能改 $4。\" >&2\nexit 1\n",
        );
    } else {
        text.push_str("exit 0\n");
    }
    text
}

/// Nothing after `exit` is parsed by cmd, so the Chinese comments sit there: in front of it they
/// could be misread on a system whose code page is not UTF-8.
fn windows(hook: &str, when: &str, args: &str, refusal: &str) -> String {
    let body = if hook == "pre-revprop-change" {
        "if not \"%~4\"==\"svn:log\" goto refuse\nif \"%~5\"==\"D\" goto refuse\nexit /b 0\n:refuse\n\
echo Only the commit message (svn:log) may be changed in this repository. 1>&2\nexit /b 1\n"
    } else {
        "exit /b 0\n"
    };
    let args = args.replace('$', "%");
    format!("@echo off\n{body}rem {hook}：{when}\nrem 参数：{args}\nrem {refusal}\n")
}

/// (when it runs, its arguments, what a non-zero exit code does)
fn describe(hook: &str) -> (&'static str, &'static str, &'static str) {
    const BEFORE: &str = "退出码 0 放行；非 0 拒绝这次操作，写到标准错误的文字会显示给操作的人。";
    const AFTER: &str = "这时操作已经完成。退出码非 0 不会撤销它，只会让操作的人看到警告和标准错误里的文字。";
    match hook {
        "start-commit" => ("准备提交前运行（还没有上传任何文件）。", "$1 仓库路径，$2 提交人，$3 客户端能力列表，$4 事务名。", BEFORE),
        "pre-commit" => ("提交写入前运行。", "$1 仓库路径，$2 事务名。", BEFORE),
        "post-commit" => ("提交完成后运行。", "$1 仓库路径，$2 版本号，$3 事务名。", AFTER),
        "pre-revprop-change" => ("修改版本属性（如提交说明）前运行。", "$1 仓库路径，$2 版本号，$3 用户，$4 属性名，$5 动作（A 新增、M 修改、D 删除）。", BEFORE),
        "post-revprop-change" => ("版本属性改完后运行。", "$1 仓库路径，$2 版本号，$3 用户，$4 属性名，$5 动作（A、M、D）。", AFTER),
        "pre-lock" => ("锁定文件前运行。", "$1 仓库路径，$2 文件路径，$3 用户，$4 锁定说明，$5 是否抢锁（0 或 1）。", BEFORE),
        "post-lock" => ("锁定文件后运行，锁定的路径从标准输入读。", "$1 仓库路径，$2 用户。", AFTER),
        "pre-unlock" => ("解锁文件前运行。", "$1 仓库路径，$2 文件路径，$3 用户，$4 锁令牌，$5 是否强制解锁（0 或 1）。", BEFORE),
        "post-unlock" => ("解锁文件后运行，解锁的路径从标准输入读。", "$1 仓库路径，$2 用户。", AFTER),
        _ => ("由 svn 在对应时机运行。", "见 SVN 文档。", BEFORE),
    }
}
// i18n-ignore-end
