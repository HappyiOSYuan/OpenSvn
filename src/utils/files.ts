// Helpers of the "all files" view: columns, kinds, formatting, name checks, sorting. No state here.
import {
  File as FileIcon,
  FileArchive,
  FileBraces,
  FileCode,
  FileCog,
  FileImage,
  FileSpreadsheet,
  FileTerminal,
  FileText,
  Folder,
  type LucideIcon,
} from "lucide-vue-next";
import type { DirItem } from "../api/types";
import { getLang, t } from "../i18n/core.ts";
import { monthDay } from "../i18n/format.ts";

// ---- columns (handoff 1) ----
export type ColKey = "st" | "rev" | "who" | "date" | "size" | "kind" | "wrev" | "mtime" | "owner";

export interface ColDef {
  key: ColKey;
  label: string;
  w: number;
  /** Width at 960 (null = the same). */
  wNarrow: number | null;
  min: number;
  right?: boolean;
  /** Hidden by default. */
  optional?: boolean;
  /** Folds away in a narrow window unless forced. */
  narrow?: boolean;
  /** First click sorts descending. */
  desc?: boolean;
}

/** English words need more room in some columns; Chinese widths stay as they were. */
const px = (zh: number, en: number) => (getLang() === "en" ? en : zh);

export const COLS: ColDef[] = [
  { key: "st", get label() { return t("状态"); }, w: 112, get wNarrow() { return px(84, 108); }, min: 72 },
  { key: "rev", get label() { return t("版本", { ctx: "column" }); }, w: 64, wNarrow: 56, min: 48, right: true, desc: true },
  { key: "who", get label() { return t("作者"); }, w: 76, wNarrow: 64, min: 56 },
  { key: "date", get label() { return t("最后修改", { ctx: "column" }); }, w: 120, wNarrow: 84, min: 84, desc: true },
  { key: "size", get label() { return t("大小"); }, w: 72, wNarrow: null, min: 56, right: true, narrow: true, desc: true },
  { key: "kind", get label() { return t("类型"); }, w: 104, wNarrow: null, min: 72, narrow: true },
  { key: "wrev", get label() { return t("工作副本版本"); }, w: 92, wNarrow: null, min: 72, right: true, optional: true, desc: true },
  { key: "mtime", get label() { return t("本地修改"); }, w: 120, wNarrow: null, min: 84, optional: true, desc: true },
  { key: "owner", get label() { return t("锁定者"); }, w: 84, wNarrow: null, min: 64, optional: true },
];
export const COL_BY_KEY = Object.fromEntries(COLS.map((c) => [c.key, c])) as Record<ColKey, ColDef>;

export type SortKey = "name" | ColKey;

// ---- kinds ----
const KIND: Record<string, [() => string, LucideIcon]> = {
  java: [() => t("Java 源文件"), FileCode],
  kt: [() => t("Kotlin 源文件"), FileCode],
  ts: [() => t("TypeScript 源文件"), FileCode],
  js: [() => t("JavaScript 源文件"), FileCode],
  vue: [() => t("Vue 组件"), FileCode],
  rs: [() => t("Rust 源文件"), FileCode],
  py: [() => t("Python 脚本"), FileCode],
  swift: [() => t("Swift 源文件"), FileCode],
  c: [() => t("C 源文件"), FileCode],
  h: [() => t("C 头文件"), FileCode],
  cpp: [() => t("C++ 源文件"), FileCode],
  go: [() => t("Go 源文件"), FileCode],
  xml: [() => t("XML 配置"), FileCode],
  html: [() => t("HTML 文档"), FileCode],
  css: [() => t("样式表"), FileCode],
  sql: [() => t("SQL 脚本"), FileCode],
  json: [() => t("JSON 数据"), FileBraces],
  yml: [() => t("YAML 配置"), FileBraces],
  yaml: [() => t("YAML 配置"), FileBraces],
  toml: [() => t("TOML 配置"), FileBraces],
  properties: [() => t("属性文件"), FileCog],
  md: [() => t("Markdown 文档"), FileText],
  txt: [() => t("文本"), FileText],
  log: [() => t("日志"), FileText],
  docx: [() => t("Word 文档"), FileText],
  doc: [() => t("Word 文档"), FileText],
  pdf: [() => t("PDF 文档"), FileText],
  xlsx: [() => t("Excel 工作簿"), FileSpreadsheet],
  xls: [() => t("Excel 工作簿"), FileSpreadsheet],
  csv: [() => t("CSV 表格"), FileSpreadsheet],
  png: [() => t("PNG 图像"), FileImage],
  jpg: [() => t("JPEG 图像"), FileImage],
  jpeg: [() => t("JPEG 图像"), FileImage],
  gif: [() => t("GIF 图像"), FileImage],
  svg: [() => t("SVG 图像"), FileImage],
  webp: [() => t("WebP 图像"), FileImage],
  ico: [() => t("图标"), FileImage],
  sh: [() => t("Shell 脚本"), FileTerminal],
  bat: [() => t("批处理脚本"), FileTerminal],
  ps1: [() => t("PowerShell 脚本"), FileTerminal],
  jar: [() => t("Java 归档"), FileArchive],
  zip: [() => t("ZIP 压缩包"), FileArchive],
  gz: [() => t("压缩包"), FileArchive],
  tar: [() => t("压缩包"), FileArchive],
  iml: [() => t("IDEA 模块"), FileCog],
  gitignore: [() => t("文本"), FileText],
};

export function extOf(name: string): string {
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : "";
}

/** [label, icon] of one item. */
export function kindOf(item: Pick<DirItem, "kind" | "name" | "status" | "external">, extRoot = false): [string, LucideIcon] {
  if (item.kind === "dir") return [extRoot || item.status === "external" ? t("外部定义的目录") : t("文件夹"), Folder];
  const kind = KIND[extOf(item.name)];
  return kind ? [kind[0](), kind[1]] : [t("文件"), FileIcon];
}

// ---- numbers and dates ----
export function fmtSize(b: number | null | undefined): string {
  if (b == null) return "—";
  if (b < 1024) return `${b} B`;
  if (b < 1048576) return `${(b / 1024).toFixed(b < 10240 ? 1 : 0).replace(/\.0$/, "")} KB`;
  if (b < 1073741824) return `${(b / 1048576).toFixed(1).replace(/\.0$/, "")} MB`;
  return `${(b / 1073741824).toFixed(1).replace(/\.0$/, "")} GB`;
}
/** 3,120 B: the exact size with thousands separators. */
export const exactBytes = (b: number) => `${b.toLocaleString("en-US")} B`;

const p2 = (n: number) => String(n).padStart(2, "0");
const dayStart = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** 今天 13:52 / 昨天 13:52 / 12月16日 13:52 / 2025年12月16日; `short` (narrow window): 13:52 / 昨天 / 12月16日. */
export function fmtWhen(value: string | number | null | undefined, short = false, now = new Date()): string {
  if (value == null || value === "") return "";
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return "";
  const diff = Math.round((dayStart(now) - dayStart(d)) / 86_400_000);
  const hm = `${p2(d.getHours())}:${p2(d.getMinutes())}`;
  if (diff === 0) return short ? hm : t("今天 {time}", { time: hm });
  if (diff === 1) return short ? t("昨天") : t("昨天 {time}", { time: hm });
  const md = monthDay(d, now);
  return short ? md : `${md} ${hm}`;
}

// ---- names ----
export const ILLEGAL = /[\\/:*?"<>|]/;
const RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;

export interface NameCheck {
  kind: "ok" | "error" | "info";
  text: string;
  /** The name in this folder that is in the way. */
  taken?: string;
}

/** The check a new name goes through (decision 7: the Windows rules everywhere). */
export function checkName(name: string, current: string, siblings: string[]): NameCheck {
  if (name.trim() === "") return { kind: "error", text: t("名称不能为空") };
  const bad = name.match(ILLEGAL);
  if (bad) return { kind: "error", text: t("名称不能包含 {char}（Windows 不允许 \\ / : * ? \" < > |），Windows 上的同事会检出失败", { char: bad[0] }) };
  if (name === "." || name === "..") return { kind: "error", text: t("名称不能是 . 或 ..") };
  if (/[. ]$/.test(name)) return { kind: "error", text: t("名称不能以点或空格结尾（Windows 不允许）") };
  if (RESERVED.test(name)) return { kind: "error", text: t("{name} 是 Windows 的保留名称，Windows 上的同事会检出失败", { name: name.split(".")[0] }) };
  if (name === current) return { kind: "ok", text: "" };
  const lower = name.toLowerCase();
  if (lower === current.toLowerCase()) {
    return { kind: "info", text: t("只改了大小写。macOS 和 Windows 的磁盘不区分大小写，OpenSvn 会分两步改名（先改成临时名再改回），按回车继续") };
  }
  if (siblings.some((s) => s !== current && s.toLowerCase() === lower)) {
    const taken = siblings.find((s) => s.toLowerCase() === lower);
    return { kind: "error", text: t("这个目录里已经有 {name}", { name: taken ?? "" }), taken };
  }
  return { kind: "ok", text: "" };
}

/** Where the extension starts (the name part that rename selects first). */
export function stemEnd(name: string): number {
  const i = name.lastIndexOf(".");
  return i > 0 ? i : name.length;
}

// ---- paths ----
export const parentOf = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
export const nameOf = (p: string) => p.slice(p.lastIndexOf("/") + 1);
export const joinPath = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
/** The `dir` argument the backend takes: "" for the root. */
export const dirKey = (p: string) => (p === "." ? "" : p);
export function ancestorsOf(p: string): string[] {
  const out: string[] = [];
  let cur = parentOf(p);
  while (cur) {
    out.unshift(cur);
    cur = parentOf(cur);
  }
  return out;
}

// ---- status ----
/** Badge letter, class and the short word of a svn item status (handoff 3). */
export interface StatusInfo {
  letter: string;
  cls: string;
  word: string;
  long: string;
}
export const STATUS: Record<string, StatusInfo> = {
  modified: { letter: "M", cls: "M", get word() { return t("修改", { ctx: "status" }); }, get long() { return t("已修改", { ctx: "status" }); } },
  added: { letter: "A", cls: "A", get word() { return t("新增", { ctx: "status" }); }, get long() { return t("新增", { ctx: "status" }); } },
  deleted: { letter: "D", cls: "D", get word() { return t("删除", { ctx: "status" }); }, get long() { return t("删除", { ctx: "status" }); } },
  replaced: { letter: "R", cls: "R", get word() { return t("替换", { ctx: "status" }); }, get long() { return t("替换", { ctx: "status" }); } },
  conflicted: { letter: "C", cls: "C", get word() { return t("冲突", { ctx: "status" }); }, get long() { return t("冲突", { ctx: "status" }); } },
  unversioned: { letter: "?", cls: "Q", get word() { return t("未跟踪", { ctx: "status" }); }, get long() { return t("未跟踪", { ctx: "status" }); } },
  missing: { letter: "!", cls: "N", get word() { return t("缺失", { ctx: "status" }); }, get long() { return t("缺失", { ctx: "status" }); } },
  ignored: { letter: "I", cls: "I", get word() { return t("已忽略", { ctx: "status" }); }, get long() { return t("已忽略", { ctx: "status" }); } },
  incomplete: { letter: "!", cls: "N", get word() { return t("不完整", { ctx: "status" }); }, get long() { return t("不完整", { ctx: "status" }); } },
  obstructed: { letter: "~", cls: "N", get word() { return t("被占用", { ctx: "status" }); }, get long() { return t("被占用", { ctx: "status" }); } },
  merged: { letter: "G", cls: "M", get word() { return t("已合并", { ctx: "status" }); }, get long() { return t("已合并", { ctx: "status" }); } },
};
const ORDER: Record<string, number> = { conflicted: 0, missing: 1, incomplete: 1, modified: 2, replaced: 3, added: 4, deleted: 5, unversioned: 6, external: 7, normal: 8, ignored: 9 };
export const statusRank = (s: string) => ORDER[s] ?? 8;

/** The item's own status says nothing about content (a directory with only a property change excepted). */
export function itemChanged(i: DirItem): boolean {
  if (i.status === "ignored" || i.status === "external") return false;
  if (i.status !== "normal") return true;
  return i.prop_status === "modified" || i.prop_status === "conflicted";
}
export const isConflict = (i: DirItem) => i.status === "conflicted" || i.prop_status === "conflicted";
export const isIgnored = (i: DirItem) => i.status === "ignored";
/** Not under svn's control (no rename, no props, no lock, no history). */
export const isUnversioned = (i: DirItem) => i.status === "unversioned" || i.status === "ignored";
export const isGone = (i: DirItem) => i.status === "missing" || i.status === "deleted";

// ---- sorting ----
const collator = new Intl.Collator("zh-CN", { numeric: true, sensitivity: "base" });
export const byName = (a: string, b: string) => collator.compare(a, b);

export type SortValue = (i: DirItem) => string | number | null;
export function sortValue(key: SortKey): SortValue {
  switch (key) {
    case "st":
      return (i) => statusRank(i.status) * 10 + (i.prop_status === "modified" ? 0 : 1);
    case "rev":
      return (i) => i.commit_revision;
    case "wrev":
      return (i) => i.revision;
    case "who":
      return (i) => i.commit_author;
    case "date":
      return (i) => (i.commit_date ? Date.parse(i.commit_date) : i.mtime);
    case "mtime":
      return (i) => i.mtime;
    case "size":
      return (i) => i.size;
    case "kind":
      return (i) => kindOf(i)[0];
    case "owner":
      return (i) => i.lock?.owner ?? null;
    default:
      return (i) => i.name;
  }
}

/** Directories first; then by the column; equal values by name. Rows without a value go last either way. */
export function sortItems(items: DirItem[], key: SortKey, dir: "asc" | "desc"): DirItem[] {
  const val = sortValue(key);
  const sign = dir === "asc" ? 1 : -1;
  return [...items].sort((a, b) => {
    const da = a.kind === "dir" ? 0 : 1;
    const db = b.kind === "dir" ? 0 : 1;
    if (da !== db) return da - db;
    if (key !== "name") {
      const va = val(a);
      const vb = val(b);
      if (va == null && vb != null) return 1;
      if (va != null && vb == null) return -1;
      if (va != null && vb != null && va !== vb) {
        const c = typeof va === "number" && typeof vb === "number" ? va - vb : collator.compare(String(va), String(vb));
        if (c !== 0) return c * sign;
      }
      return byName(a.name, b.name);
    }
    return byName(a.name, b.name) * sign;
  });
}

// ---- globs (svn:ignore lines) ----
export function globToRegExp(pattern: string): RegExp {
  let re = "";
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === "*") re += ".*";
    else if (c === "?") re += ".";
    else if (c === "[") {
      const end = pattern.indexOf("]", i + 1);
      if (end > i + 1) {
        re += `[${pattern.slice(i + 1, end).replace(/^!/, "^").replace(/\\/g, "\\\\")}]`;
        i = end;
      } else re += "\\[";
    } else re += c.replace(/[.+^${}()|\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}
export const globMatch = (pattern: string, name: string) => globToRegExp(pattern).test(name);
export const rulesOf = (value: string | undefined | null) =>
  (value ?? "")
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

/** Splits `text` around the case-insensitive matches of `q` (for highlighting). */
export function hlParts(text: string, q: string): { t: string; hit: boolean }[] {
  const needle = q.trim().toLowerCase();
  if (!needle) return [{ t: text, hit: false }];
  const out: { t: string; hit: boolean }[] = [];
  const low = text.toLowerCase();
  let at = 0;
  for (;;) {
    const i = low.indexOf(needle, at);
    if (i < 0) break;
    if (i > at) out.push({ t: text.slice(at, i), hit: false });
    out.push({ t: text.slice(i, i + needle.length), hit: true });
    at = i + needle.length;
  }
  if (at < text.length) out.push({ t: text.slice(at), hit: false });
  return out;
}
