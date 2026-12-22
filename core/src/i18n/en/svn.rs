pub const TABLE: &[(&str, &str)] = &[
    ("SVN 命令执行失败：{detail}", "svn command failed: {detail}"),
    ("SVN 未安装或不在 PATH 中", "svn is not installed or not on the PATH"),
    ("解析输出失败：{detail}", "Could not read the svn output: {detail}"),
    ("无效的 SVN 参数：{detail}", "Invalid svn argument: {detail}"),
    ("SVN 操作超时", "The svn operation timed out"),
    ("操作已取消", "Operation cancelled"),
    ("无法读取 svn 输出", "Could not read the svn output"),
    ("SVN 可执行文件配置锁已损坏", "The lock on the svn executable setting is broken"),
    (
        "SVN 命令成功退出但没有任何输出：svn {args}\n{program} 的输出未能送达 OpenSvn，可能是透明加密或数据防泄漏软件的进程策略所致。请联系管理员，将 OpenSvn 及其启动的 SVN 程序加入策略。",
        "svn exited successfully but printed nothing: svn {args}\nThe output of {program} did not reach OpenSvn. Transparent encryption or data loss prevention software may be blocking it. Ask your administrator to allow OpenSvn and the svn programs it starts.",
    ),
    ("文件在外部被修改过，请重新打开", "The file was changed by another program. Open it again"),
    ("需要为每个冲突块都做出选择", "Choose a side for every conflict block"),
    ("参数无效：{detail}", "Invalid parameters: {detail}"),
];
