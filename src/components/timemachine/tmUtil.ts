import { ArchiveRestore, CopyPlus, ArrowDownToLine, EyeOff, FileClock, FileDiff, Undo2 as UndoIc, FileX, GitBranch, GitMerge, Merge, MoveRight, Tag, Trash2, Undo2 } from "lucide-vue-next";
import type { Component } from "vue";
import type { SnapshotFile, SnapshotKind, SnapshotSummary } from "../../api/types";
import { formatSize } from "../../utils/format";

/** 快照行的图标（tm handoff 2.2）。 */
export const KIND_ICON: Record<SnapshotKind, Component> = {
  revert: Undo2,
  delete_unversioned: Trash2,
  conflict: GitMerge,
  tree_conflict: FileX,
  update: ArrowDownToLine,
  switch: GitBranch,
  merge: Merge,
  move: MoveRight,
  delete: Trash2,
  ignore: EyeOff,
  prop: Tag,
  restore: ArchiveRestore,
  revert_commit: UndoIc,
  restore_rev: FileClock,
  hunk: Undo2,
  patch: FileDiff,
  extmerge: GitMerge,
  copy: CopyPlus,
};

/** 预览条和状态舱里的「xx前」：还原前、删除前、覆盖前、移除前、更新前、恢复前。 */
export function verbOf(s: Pick<SnapshotSummary, "kind">): string {
  switch (s.kind) {
    case "revert":
      return "还原";
    case "delete_unversioned":
      return "删除";
    case "conflict":
      return "覆盖";
    case "tree_conflict":
      return "移除";
    case "update":
      return "更新";
    case "switch":
      return "切换";
    case "merge":
      return "合并";
    case "move":
      return "移动";
    case "delete":
      return "删除";
    case "ignore":
    case "prop":
      return "修改";
    case "hunk":
      return "还原一处改动";
    case "patch":
      return "应用补丁";
    case "copy":
      return "复制";
    case "extmerge":
      return "用外部工具解决冲突";
    case "revert_commit":
      return "撤销提交";
    case "restore_rev":
      return "恢复文件";
    default:
      return "恢复";
  }
}

const p2 = (n: number) => String(n).padStart(2, "0");
export const hm = (ts: number) => {
  const d = new Date(ts);
  return `${p2(d.getHours())}:${p2(d.getMinutes())}`;
};

/** 「现在」：demo 模式把它钉在设计稿的那一天，其余时候是系统时间。 */
let clock: () => number = () => Date.now();
export function setTmClock(f: () => number) {
  clock = f;
}

/** 「现在」的时间戳（demo 模式钉在设计稿那天）。 */
export const nowTs = () => clock();

function startOfDay(ts: number): number {
  const d = new Date(ts);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}
/** 今天 / 昨天 / 12月16日 */
export function dayLabel(ts: number, now = clock()): string {
  const diff = Math.round((startOfDay(now) - startOfDay(ts)) / 86_400_000);
  if (diff <= 0) return "今天";
  if (diff === 1) return "昨天";
  const d = new Date(ts);
  return `${d.getMonth() + 1}月${d.getDate()}日`;
}
/** 今天 14:30 */
export const whenLabel = (ts: number) => `${dayLabel(ts)} ${hm(ts)}`;

export const fileNameOf = (p: string) => p.slice(p.lastIndexOf("/") + 1) || p;

/** 第 3 行的前缀：冲突、树冲突。 */
export function kindPrefix(s: Pick<SnapshotSummary, "kind">): string {
  return s.kind === "conflict" ? "冲突，" : s.kind === "tree_conflict" ? "树冲突，" : "";
}

export const sizeText = (bytes: number) => (bytes <= 0 ? "0 KB" : formatSize(bytes));

const BADGE: Record<string, [string, string]> = {
  modified: ["M", "M"],
  replaced: ["M", "M"],
  normal: ["M", "M"],
  added: ["A", "A"],
  deleted: ["D", "D"],
  unversioned: ["U", "?"],
  conflicted: ["C", "C"],
  missing: ["X", "!"],
};
/** [CSS 类, 字符] */
export const badgeOf = (f: Pick<SnapshotFile, "status_before">): [string, string] => BADGE[f.status_before] ?? ["M", "M"];

/** 确认步骤里每个文件右侧写的动作。 */
export function actionText(f: SnapshotFile, kind: SnapshotKind): string {
  if (kind === "tree_conflict") return "写回并重新加入";
  switch (f.restore_action) {
    case "write_add":
      return "写回并重新加入";
    case "write_untracked":
      return "写回，保持未跟踪";
    case "write_mine":
      return "写回你的版本";
    case "write_replace":
      return "写回并恢复移动记录";
    case "delete":
      return "重新标记删除";
    case "mkdir_add":
      return "新建并重新加入";
    case "props":
      return "恢复属性";
    default:
      return "写回内容";
  }
}

/** 恢复完成后工作区行上的标签。 */
export function restoredTag(f: Pick<SnapshotFile, "restore_action">): string {
  if (f.restore_action === "write_add" || f.restore_action === "mkdir_add") return "已恢复并重新加入";
  if (f.restore_action === "delete") return "已恢复删除标记";
  return "已恢复";
}

export const MB50 = 50 * 1024 * 1024;
