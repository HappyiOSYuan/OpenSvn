// Small pure helpers of the repository browser: addresses, names, icons, wording.
import {
  File as FileIcon,
  FileCode,
  FileImage,
  FileSpreadsheet,
  FileText,
  type LucideIcon,
} from "lucide-vue-next";
import type { CommandError, RepoEntry } from "../api/types";
import { byName, extOf, parentOf } from "./files";
import { t } from "../i18n/core.ts";

export { parentOf, nameOf, joinPath } from "./files";

/** The address of `path` (below the repository root, decoded, "" = the root). */
export function urlOf(root: string, path: string): string {
  const base = root.replace(/\/+$/, "");
  if (!path) return base;
  return `${base}/${path.split("/").map(encodeURIComponent).join("/")}`;
}

/** `https://svn.yunhe-tech.cn/repos/x` -> `svn.yunhe-tech.cn`; a file:// repository has no host. */
export function hostOf(url: string): string {
  const m = url.match(/^[a-z+]+:\/\/(?:[^@/]*@)?([^/:]+)/i);
  return m?.[1] ?? "";
}
export const isFileUrl = (url: string) => /^file:/i.test(url);
export const groupKeyOf = (url: string) => (isFileUrl(url) ? "file" : hostOf(url) || url);
export const groupLabelOf = (url: string) => (isFileUrl(url) ? t("本机") : hostOf(url) || url);

// ---- icons ----
const CODE = new Set(["java", "xml", "yml", "yaml", "kt", "ts", "tsx", "js", "jsx", "vue", "json", "html", "css", "scss", "py", "rb", "go", "rs", "c", "h", "cpp", "cs", "sh", "sql", "gradle", "properties", "toml", "swift", "php"]);
const TEXT = new Set(["md", "txt", "doc", "docx", "rtf", "pdf", "log"]);
const IMAGE = new Set(["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico"]);
const SHEET = new Set(["xls", "xlsx", "csv", "numbers"]);

export function fileIcon(name: string): LucideIcon {
  const ext = extOf(name);
  if (CODE.has(ext)) return FileCode;
  if (TEXT.has(ext)) return FileText;
  if (IMAGE.has(ext)) return FileImage;
  if (SHEET.has(ext)) return FileSpreadsheet;
  return FileIcon;
}
export const isImageName = (name: string) => IMAGE.has(extOf(name)) && ["png", "jpg", "jpeg", "gif", "webp", "svg"].includes(extOf(name));

/** Directories first, then by name (Chinese by pinyin, digits by value). */
export function sortEntries<T extends { name: string; kind: string }>(list: T[]): T[] {
  return [...list].sort((a, b) => (a.kind === b.kind ? 0 : a.kind === "dir" ? -1 : 1) || byName(a.name, b.name));
}

// ---- wording ----
const KIND_WORD: Record<string, string> = {
  get java() { return t("Java 源文件"); },
  get xml() { return t("XML 文件"); },
  get yml() { return t("YAML 文件"); },
  get yaml() { return t("YAML 文件"); },
  get md() { return t("Markdown 文档"); },
  get txt() { return t("文本文件"); },
  get csv() { return t("CSV 表格"); },
  get xlsx() { return t("Excel 表格"); },
  get xls() { return t("Excel 表格"); },
  get docx() { return t("Word 文档"); },
  get doc() { return t("Word 文档"); },
  get pdf() { return t("PDF 文档"); },
  get png() { return t("PNG 图片"); },
  get jpg() { return t("JPEG 图片"); },
  get jpeg() { return t("JPEG 图片"); },
  get gif() { return t("GIF 图片"); },
  get svg() { return t("SVG 图片"); },
  get webp() { return t("WebP 图片"); },
  get json() { return t("JSON 文件"); },
  get properties() { return t("配置文件"); },
  get sql() { return t("SQL 脚本"); },
  get sh() { return t("Shell 脚本"); },
  get zip() { return t("压缩包"); },
  get jar() { return t("Java 包"); },
};
export const kindWord = (e: Pick<RepoEntry, "name" | "kind">) => (e.kind === "dir" ? t("目录") : KIND_WORD[extOf(e.name)] ?? t("文件"));

/** The "trunk" / "branches/x" / "tags/x" layers: the copy dialog starts as "branch" there. */
export const isBranchLayer = (p: string) => /^(.*\/)?(trunk|branches\/[^/]+|tags\/[^/]+)$/.test(p);

/** The refusal kinds the server answers a change with. */
export const isRejection = (e: CommandError) => e.kind === "authz_denied" || e.kind === "hook_rejected";
/** The tree moved on after it was read: the name is taken, the item is gone, the directory changed. */
export const isStale = (e: CommandError) => e.kind === "target_exists" || e.kind === "not_found" || e.kind === "out_of_date";

/** First line of an svn message, for a one-line status. */
export const firstLine = (s: string) => s.split("\n").find((l) => l.trim())?.replace(/^svn:\s*(\(W?E\d+\)\s*)?(E\d+:\s*)?/, "").trim() ?? s;

/** The commit-message wording of the branch dialog. */
export function copyMessage(kind: "copy" | "branch" | "tag", name: string, from: string): string {
  if (kind === "branch") return t("创建分支 {name}", { name });
  if (kind === "tag") return t("创建标签 {name}", { name });
  return t("复制 {from} 为 {name}", { from, name });
}

export const ancestorsFrom = (p: string): string[] => {
  const out: string[] = [];
  let cur = p;
  while (cur) {
    out.unshift(cur);
    cur = parentOf(cur);
  }
  return out;
};

/** A middle-shortened directory for a name prefix button (`…/fee/`). */
export function shortDir(dir: string): string {
  if (!dir) return "/";
  const parts = dir.split("/");
  return parts.length > 2 ? `…/${parts[parts.length - 1]}/` : `${dir}/`;
}

/** svn's `K bytes` style: `3.4 MB`. */
export function bytesText(b: number | null | undefined): string {
  if (b == null) return "—";
  if (b < 1024) return `${b} B`;
  if (b < 1048576) return `${(b / 1024).toFixed(b < 10240 ? 1 : 0).replace(/\.0$/, "")} KB`;
  return `${(b / 1048576).toFixed(1).replace(/\.0$/, "")} MB`;
}

/** Same order as `sortEntries`, for entries from a listing. */
export const byDirsFirst = sortEntries;
export { joinPath as joinRepoPath } from "./files";
