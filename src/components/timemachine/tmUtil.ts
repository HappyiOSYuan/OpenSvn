import { getLang, t } from "../../i18n";
import { ArchiveRestore, CopyPlus, ArrowDownToLine, EyeOff, FileClock, FileDiff, Undo2 as UndoIc, FileX, GitBranch, GitMerge, Merge, MoveRight, Tag, Trash2, Undo2 } from "lucide-vue-next";
import type { Component } from "vue";
import type { SnapshotFile, SnapshotKind, SnapshotSummary } from "../../api/types";
import { dayLabel as dayText, formatSize } from "../../i18n";
import { daysAgo } from "../../i18n/format";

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

/** Titles that only say what was done and how many items: matched in either language and said again in the current one. */
// i18n-ignore-start: patterns that read titles already stored on disk
const COUNTED: [RegExp, (n: number) => string][] = [
  [/^(?:还原 (\d+) 个文件|Revert (\d+) files?)$/, (n) => t("还原 {n} 个文件", { n })],
  [/^(?:删除 (\d+) 个未跟踪文件|Delete (\d+) unversioned files?)$/, (n) => t("删除 {n} 个未跟踪文件", { n })],
  [/^(?:删除 (\d+) 项|Delete (\d+) items?)$/, (n) => t("删除 {n} 项", { n })],
];
// i18n-ignore-end

/**
 * A snapshot title is stored in the language of the day it was made. `current` is false when it could
 * not be said again: such a title is shown as it is, without words wrapped around it.
 */
export function snapTitle(s: Pick<SnapshotSummary, "kind" | "title" | "update">): { text: string; current: boolean } {
  if (s.kind === "update" && s.update) return { text: t("更新到 r{revision}", { revision: s.update.to_rev }), current: true };
  for (const [re, say] of COUNTED) {
    const m = re.exec(s.title);
    if (m) return { text: say(Number(m[1] ?? m[2])), current: true };
  }
  return { text: s.title, current: /[\u4e00-\u9fff]/.test(s.title) === (getLang() === "zh") };
}

/** "Before {title}" under a restore dialog's heading. */
export function beforeTitle(s: Pick<SnapshotSummary, "kind" | "title" | "update">): string {
  const { text, current } = snapTitle(s);
  return current || getLang() === "zh" ? t("{title}之前", { title: text }) : text;
}

/** 预览条和状态舱里的「xx前」：还原前、删除前、覆盖前、移除前、更新前、恢复前。 */
export function verbOf(s: Pick<SnapshotSummary, "kind">): string {
  switch (s.kind) {
    case "revert":
      return t("还原", { ctx: "verb" });
    case "delete_unversioned":
      return t("删除", { ctx: "verb" });
    case "conflict":
      return t("覆盖", { ctx: "verb" });
    case "tree_conflict":
      return t("移除", { ctx: "verb" });
    case "update":
      return t("更新", { ctx: "verb" });
    case "switch":
      return t("切换", { ctx: "verb" });
    case "merge":
      return t("合并", { ctx: "verb" });
    case "move":
      return t("移动", { ctx: "verb" });
    case "delete":
      return t("删除", { ctx: "verb" });
    case "ignore":
    case "prop":
      return t("修改", { ctx: "verb" });
    case "hunk":
      return t("还原一处改动", { ctx: "verb" });
    case "patch":
      return t("应用补丁", { ctx: "verb" });
    case "copy":
      return t("复制", { ctx: "verb" });
    case "extmerge":
      return t("用外部工具解决冲突", { ctx: "verb" });
    case "revert_commit":
      return t("撤销提交", { ctx: "verb" });
    case "restore_rev":
      return t("恢复文件", { ctx: "verb" });
    default:
      return t("恢复", { ctx: "verb" });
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

/** 今天 / 昨天 / 12月16日 */
export const dayLabel = (ts: number, now = clock()): string => dayText(ts, now);
export const isToday = (ts: number): boolean => daysAgo(new Date(ts), new Date(clock())) <= 0;
/** 今天 14:30 */
export const whenLabel = (ts: number) => `${dayLabel(ts)} ${hm(ts)}`;

export const fileNameOf = (p: string) => p.slice(p.lastIndexOf("/") + 1) || p;

/** 第 3 行的前缀：冲突、树冲突。 */
export function kindPrefix(s: Pick<SnapshotSummary, "kind">): string {
  return s.kind === "conflict" ? t("冲突，") : s.kind === "tree_conflict" ? t("树冲突，") : "";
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
  if (kind === "tree_conflict") return t("写回并重新加入");
  switch (f.restore_action) {
    case "write_add":
      return t("写回并重新加入");
    case "write_untracked":
      return t("写回，保持未跟踪");
    case "write_mine":
      return t("写回你的版本");
    case "write_replace":
      return t("写回并恢复移动记录");
    case "delete":
      return t("重新标记删除");
    case "mkdir_add":
      return t("新建并重新加入");
    case "props":
      return t("恢复属性");
    default:
      return t("写回内容");
  }
}

/** 恢复完成后工作区行上的标签。 */
export function restoredTag(f: Pick<SnapshotFile, "restore_action">): string {
  if (f.restore_action === "write_add" || f.restore_action === "mkdir_add") return t("已恢复并重新加入");
  if (f.restore_action === "delete") return t("已恢复删除标记");
  return t("已恢复");
}

export const MB50 = 50 * 1024 * 1024;
