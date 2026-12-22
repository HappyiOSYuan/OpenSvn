//! English for core/src/extras.

pub const TABLE: &[(&str, &str)] = &[
    // extras/cmdlog.rs
    ("命令记录出错：{e}", "Command log error: {e}"),
    ("无法创建目录：{e}", "Could not create the folder: {e}"),
    ("命令记录被占用", "The command log is busy"),
    ("命令记录不可用（记录文件无法打开）", "The command log is not available (the log file cannot be opened)"),
    // extras/cmds.rs
    ("图片太大，无法比较", "The image is too large to compare"),
    ("需要{what}", "Missing {what}"),
    ("工作副本路径", "working copy path"),
    ("文件路径", "file path"),
    ("无法读取 {target}：{e}", "Could not read {target}: {e}"),
    ("这个路径在仓库里不存在", "This path does not exist in the repository"),
    ("没有要看的文件或目录", "There is no file or folder to show"),
    ("需要工作副本路径", "A working copy path is required"),
    ("无法确定这个路径在仓库里的位置", "Could not tell where this path is in the repository"),
    ("这条记录已经被清理", "This entry has already been cleared"),
    ("正在取 {name}", "Getting {name}"),
    ("已取到 {name}", "Got {name}"),
    // extras/image.rs
    ("无法读取图片：{e}", "Could not read the image: {e}"),
    ("无法解码图片：{e}", "Could not decode the image: {e}"),
    ("无法编码图片：{e}", "Could not encode the image: {e}"),
    ("不认识的图片来源：{t}", "Unknown image source: {t}"),
    // extras/preview.rs
    ("没有要快速查看的文件", "There is no file for Quick Look"),
    ("需要完整路径：{p}", "A full path is required: {p}"),
    ("这个系统没有系统快速查看，请使用应用内的预览面板", "This system has no Quick Look. Use the preview panel in the app"),
    ("文件不存在：{p}", "The file does not exist: {p}"),
    ("没有找到 qlmanage，无法使用系统快速查看", "qlmanage was not found, so Quick Look is not available"),
    ("没能打开快速查看：{e}", "Could not open Quick Look: {e}"),
    ("无法创建临时目录：{e}", "Could not create a temporary folder: {e}"),
    ("文件", "File"),
    ("文件不存在：{path}", "The file does not exist: {path}"),
    ("不是文件：{path}", "Not a file: {path}"),
    ("无法读取：{e}", "Could not read: {e}"),
    // extras/timeline.rs
    ("历史缓存被占用", "The history cache is busy"),
    // exported command log
    ("# OpenSvn 命令记录（密码已打码）\n", "# OpenSvn command log (passwords masked)\n"),
    ("{seconds} 秒", "{seconds} s"),
    ("运行中", "running"),
    (" 工作副本：{wc}", " Working copy: {wc}"),
    ("(二进制内容，{size} 字节，不写进记录)\n", "(binary content, {size} bytes, not written to the log)\n"),
    ("输出", "Output"),
    ("错误", "Errors"),
    ("(输出超过 64 KB，已截断)\n", "(output over 64 KB, truncated)\n"),
    ("备注：{note}\n", "Note: {note}\n"),
];
