//! English for core/src/repo.

pub const TABLE: &[(&str, &str)] = &[
    // repo/bookmarks.rs
    ("无法保存仓库书签：{e}", "Could not save the repository bookmarks: {e}"),
    ("没有这个书签：{id}", "There is no bookmark {id}"),
    ("svn 没有报告仓库根", "svn did not report the repository root"),
    ("书签名不能为空", "The bookmark name cannot be empty"),
    ("这个书签是从工作副本带出的，不能删除，只能隐藏", "This bookmark comes from a working copy. You can hide it but not delete it"),
    // repo/browse.rs
    ("svn info 没有返回内容", "svn info returned nothing"),
    ("{name} 是二进制文件，无法逐行追溯", "{name} is a binary file, so it cannot be blamed line by line"),
    // repo/depth.rs
    ("未知的深度：{depth}（可用 empty、files、immediates、infinity）", "Unknown depth: {depth} (use empty, files, immediates or infinity)"),
    ("{rel} 里有 {n} 处没有提交的改动，排除会把它从本地删掉。先提交或还原这些改动，再排除", "{rel} has {n} uncommitted {n|change|changes}, and excluding it would delete {n|it|them} from disk. Commit or revert {n|it|them} first, then exclude"),
    // repo/edit.rs
    ("{name} 已经存在", "{name} already exists"),
    ("没有选中任何项目", "No items are selected"),
    ("不能把 {name} 放到它自己的里面", "You cannot put {name} into itself"),
    ("目标目录不存在：{name}", "The destination folder does not exist: {name}"),
    ("{name} 已经在这个目录里了", "{name} is already in this folder"),
    ("要放进同一个目录的项目里有重名的", "Some items going into the same folder have the same name"),
    ("改名或复制成新名字只能选一个项目", "Select only one item to rename or to copy under a new name"),
    ("未知的复制类型：{kind}", "Unknown copy type: {kind}"),
    ("没有更早的版本可以恢复", "There is no earlier revision to restore"),
    ("恢复 {name}", "Restore {name}"),
    ("{name} 已被 {who} 锁定", "{name} is locked by {who}"),
    ("{name} 没有被锁定，或者锁已经失效", "{name} is not locked, or the lock is no longer valid"),
    // repo/mod.rs
    ("不是仓库地址：{url}", "Not a repository URL: {url}"),
    ("说明不能为空", "The message cannot be empty"),
    ("svn 没有报告新版本号", "svn did not report the new revision number"),
    // repo/transfer.rs
    ("找不到 {path}", "{path} was not found"),
    ("无法读取 {path}：{e}", "Could not read {path}: {e}"),
    ("找不到 {local}", "{local} was not found"),
    ("来源和保存位置不能为空", "The source and the destination cannot be empty"),
    ("导出工作副本里的文件不能指定版本", "You cannot choose a revision when exporting from a working copy"),
    ("{dest} 不是空目录，换一个位置", "{dest} is not an empty folder. Choose another location"),
    ("{dest} 已经存在", "{dest} already exists"),
    // repo/wccopy.rs
    ("不能把 {from} 复制到它自己的里面", "You cannot copy {from} into itself"),
    ("目标文件夹不存在：{parent}", "The destination folder does not exist: {parent}"),
    ("{from} 还没有纳入版本管理，不能带着历史复制", "{from} is not under version control yet, so it cannot be copied with history"),
    ("复制 {name}", "Copy {name}"),
    ("这不是一条可撤销的复制快照", "This is not a copy snapshot you can undo"),
    ("{to} 已经提交或已经变了，没法撤销复制", "{to} has been committed or changed since, so the copy cannot be undone"),
    // bookmarks.rs: change the address
    ("这个地址上是另一个仓库，没有修改。要看它请新添加一个书签。", "This address holds a different repository, so nothing was changed. Add a new bookmark to view it."),
    ("这个地址已经有书签「{name}」，没有修改。", "The bookmark \"{name}\" already uses this address. Nothing was changed."),
];
