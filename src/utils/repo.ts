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
export const groupLabelOf = (url: string) => (isFileUrl(url) ? "本机" : hostOf(url) || url);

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
  java: "Java 源文件",
  xml: "XML 文件",
  yml: "YAML 文件",
  yaml: "YAML 文件",
  md: "Markdown 文档",
  txt: "文本文件",
  csv: "CSV 表格",
  xlsx: "Excel 表格",
  xls: "Excel 表格",
  docx: "Word 文档",
  doc: "Word 文档",
  pdf: "PDF 文档",
  png: "PNG 图片",
  jpg: "JPEG 图片",
  jpeg: "JPEG 图片",
  gif: "GIF 图片",
  svg: "SVG 图片",
  webp: "WebP 图片",
  json: "JSON 文件",
  properties: "配置文件",
  sql: "SQL 脚本",
  sh: "Shell 脚本",
  zip: "压缩包",
  jar: "Java 包",
};
export const kindWord = (e: Pick<RepoEntry, "name" | "kind">) => (e.kind === "dir" ? "目录" : KIND_WORD[extOf(e.name)] ?? "文件");

/** The "trunk" / "branches/x" / "tags/x" layers: the copy dialog starts as "branch" there. */
export const isBranchLayer = (p: string) => /^(.*\/)?(trunk|branches\/[^/]+|tags\/[^/]+)$/.test(p);

/** The refusal kinds the server answers a change with. */
export const isRejection = (e: CommandError) => e.kind === "authz_denied" || e.kind === "hook_rejected";
/** The tree moved on after it was read: the name is taken, the item is gone, the directory changed. */
export const isStale = (e: CommandError) => e.kind === "target_exists" || e.kind === "not_found" || e.kind === "out_of_date";

/** First line of an svn message, for a one-line status. */
export const firstLine = (s: string) => s.split("\n").find((l) => l.trim())?.replace(/^svn:\s*(\(W?E\d+\)\s*)?(E\d+:\s*)?/, "").trim() ?? s;

/** ` 2`, ` 3` ... for a name that is taken; mirrors the backend's copy-in-working-copy rule. */
export function copyName(name: string, isDir: boolean, taken: Set<string>): string {
  const dot = isDir ? -1 : name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : "";
  const first = `${stem}-copy${ext}`;
  if (!taken.has(first)) return first;
  for (let n = 2; n < 100; n++) {
    const cand = `${stem}-copy ${n}${ext}`;
    if (!taken.has(cand)) return cand;
  }
  return first;
}

/** The commit-message wording of the branch dialog. */
export function copyMessage(kind: "copy" | "branch" | "tag", name: string, from: string): string {
  if (kind === "branch") return `创建分支 ${name}`;
  if (kind === "tag") return `创建标签 ${name}`;
  return `复制 ${from} 为 ${name}`;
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
