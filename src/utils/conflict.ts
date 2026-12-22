import { platformName } from "../platform";
import { t } from "../i18n";
import type { ConflictBlock, ConflictDetail, TreeConflict } from "../api/types";

/** "回收站" on Windows and Linux, "废纸篓" on macOS. The only place that decides it. */
export function trashName(): string {
  return platformName.value === "macos" ? t("废纸篓") : t("回收站");
}
/** "访达" on macOS, "资源管理器" elsewhere. */
export function fileManagerName(): string {
  return platformName.value === "macos" ? t("访达") : t("资源管理器");
}
/** Replace the word 回收站 in a sentence with what this system calls it. */
export function plat(text: string): string {
  return text.split(t("回收站")).join(trashName());
}

export type BlockMode = "pending" | "mine" | "theirs" | "both" | "manual";

/** The lines a block turns into for a choice (manual text is split on newlines). */
export function resultLines(block: ConflictBlock, mode: BlockMode, text: string): string[] {
  switch (mode) {
    case "mine":
      return block.mine;
    case "theirs":
      return block.theirs;
    case "both":
      return [...block.mine, ...block.theirs];
    case "manual":
      return text === "" ? [] : text.split("\n");
    default:
      return [];
  }
}

export interface LineBase {
  mine: number;
  theirs: number;
  base: number;
}

/**
 * Line numbers (from 1) at which each block's content starts in the user's own file, in the
 * server's file and in the base file. The conflicted file has marker lines and both versions
 * stacked, so a block's position there is not the position in any of the three.
 */
export function lineBases(blocks: ConflictBlock[]): LineBase[] {
  let dropMine = 0;
  let dropTheirs = 0;
  let dropBase = 0;
  const out: LineBase[] = [];
  for (const b of blocks) {
    const first = b.start_line + 1;
    out.push({ mine: first - dropMine, theirs: first - dropTheirs, base: first - dropBase });
    const total = b.end_line - b.start_line + 1;
    const baseLen = b.base?.length ?? 0;
    // Everything of the block except the lines that belong to a version stays out of it.
    dropMine += total - b.mine.length;
    dropTheirs += total - b.theirs.length;
    dropBase += total - baseLen;
  }
  return out;
}

/** "165 至 166 行", "165 行" or "第 165 行之前" for an empty side. */
export function rangeText(start: number, count: number): string {
  if (count <= 0) return t("第 {start} 行之前", { start });
  return count === 1 ? t("{start} 行", { start }) : t("{start} 至 {start2} 行", { start, start2: start + count - 1 });
}

/** One decimal: 42.8 KB. */
export function sizeText(bytes: number | null | undefined): string {
  if (bytes == null) return "";
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export type TreeKind = "edit-delete" | "delete-edit" | "add-add" | "other";

export function treeKind(item: TreeConflict | null | undefined): TreeKind {
  if (!item) return "other";
  if (item.reason === "edit" && item.action === "delete") return "edit-delete";
  if (item.reason === "delete" && item.action === "edit") return "delete-edit";
  if (item.action === "add" && ["add", "unversioned", "obstruction"].includes(item.reason)) return "add-add";
  return "other";
}

export const TREE_TITLE: Record<TreeKind, string> = {
  get "edit-delete"() {
    return t("本地修改了文件，服务器删除了它");
  },
  get "delete-edit"() {
    return t("本地删除了文件，服务器修改了它");
  },
  get "add-add"() {
    return t("本地和服务器都新增了同名文件");
  },
  get other() {
    return t("树冲突（请参考下方 svn 原始说明）");
  },
};

/** The chip in the file list. */
export function conflictTag(detail: ConflictDetail | null, statusKinds: string[], chosen: number, phase: "idle" | "saving" | "failed"): { text: string; tone: "err" | "warn" | "ok" | "mine" | "neutral" } {
  if (phase === "saving") return { text: t("保存中"), tone: "mine" };
  if (phase === "failed") return { text: t("保存失败"), tone: "err" };
  const kind = detail?.kind ?? (statusKinds[0] === "property" ? "property" : statusKinds[0] === "tree" ? "tree" : "text");
  if (kind === "tree") return { text: t("树冲突"), tone: "warn" };
  if (kind === "property") return { text: t("属性"), tone: "warn" };
  if (kind === "binary") return { text: t("二进制"), tone: "neutral" };
  const total = detail?.blocks.length;
  if (!detail || !total) return { text: t("文本"), tone: "err" };
  if (chosen >= total) return { text: t("待保存 {total} / {total}", { total }), tone: "ok" };
  return { text: t("文本 {chosen} / {total}", { chosen, total }), tone: chosen === 0 ? "err" : "warn" };
}

/** "a/b/c/d/e/" -> "a/b/…/d/e/": keep the first and last directories when it is long. */
export function segEllipsis(dir: string, max = 48): string {
  if (dir.length <= max) return dir;
  const trailing = dir.endsWith("/");
  const parts = dir.split("/").filter((p) => p !== "");
  for (let head = Math.min(3, parts.length - 1); head >= 1; head--) {
    for (let tail = Math.min(2, parts.length - head - 1); tail >= 1; tail--) {
      const text = `${parts.slice(0, head).join("/")}/.../${parts.slice(parts.length - tail).join("/")}${trailing ? "/" : ""}`;
      if (text.length <= max || (head === 1 && tail === 1)) return text;
    }
  }
  return dir;
}
