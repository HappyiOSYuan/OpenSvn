import type { SvnStatus } from "../api/types";

export type Cat = "conflict" | "modified" | "added" | "untracked" | "missing";

export const CAT_ORDER: Cat[] = ["conflict", "modified", "added", "untracked", "missing"];
export const CAT_LABEL: Record<Cat, string> = {
  conflict: "冲突",
  modified: "修改",
  added: "新增",
  untracked: "未跟踪",
  missing: "缺失",
};

const IGNORED = new Set(["ignored", "external"]);

/** The five groups of the workspace table; ignored and external entries do not show. */
export function categoryOf(s: SvnStatus): Cat | null {
  const code = s.status_code || s.status;
  if (code === "conflicted" || s.prop_status === "conflicted") return "conflict";
  if (code === "unversioned") return "untracked";
  if (code === "missing" || code === "incomplete") return "missing";
  if (code === "added") return "added";
  if (IGNORED.has(code)) return null;
  return "modified";
}

/** Files `svn commit` may take: modified, added, deleted and replaced ones. */
export function isCommitable(cat: Cat | null): boolean {
  return cat === "modified" || cat === "added";
}

/** `dir` keeps its trailing slash ("src/a/"), empty for files in the root. */
export function splitPath(path: string): { name: string; dir: string } {
  const i = path.lastIndexOf("/");
  return i < 0 ? { name: path, dir: "" } : { name: path.slice(i + 1), dir: path.slice(0, i + 1) };
}

export function badgeKind(s: SvnStatus): "conflict" | "prop" | "modified" | "added" | "untracked" | "missing" | "deleted" {
  const cat = categoryOf(s) ?? "modified";
  // Only the properties conflict: svn status shows C in the property column, not the first.
  if (cat === "conflict" && s.status_code !== "conflicted") return "prop";
  if (cat === "modified" && (s.status_code === "deleted")) return "deleted";
  return cat;
}

/** Same ordering the table shows: conflicts first, then by path. */
export function comparePath(a: { path: string }, b: { path: string }): number {
  return a.path.localeCompare(b.path, "zh-CN");
}

export function branchOf(url: string | null | undefined): string {
  const m = (url ?? "").match(/\/(trunk|branches\/[^/]+|tags\/[^/]+)(?:\/|$)/);
  return m ? m[1] : "";
}

/** Shorten a long path in the middle ("src/modules/…/Handler.java"), keeping the file name visible. */
export function middleEllipsis(text: string, max = 32): string {
  if (text.length <= max) return text;
  const tail = Math.ceil((max - 1) * 0.62);
  return `${text.slice(0, max - 1 - tail)}…${text.slice(text.length - tail)}`;
}

/** order-gateway from .../order-gateway/trunk or .../order-gateway/branches/x */
export function checkoutRepoName(url: string): string {
  const segs = url.replace(/[/\\]+$/, "").split("/").filter(Boolean);
  if (segs.length && /^(trunk)$/i.test(segs[segs.length - 1])) segs.pop();
  else if (segs.length > 1 && /^(branches|tags)$/i.test(segs[segs.length - 2])) segs.splice(-2);
  return segs[segs.length - 1] ?? "";
}

/** 状态舱标题里的检出名：order-gateway/trunk（从地址推出，推不出就用目录名）。 */
export function checkoutPodName(url: string, dest: string): string {
  const segs = url.replace(/[/\\]+$/, "").split("/").filter(Boolean);
  const last = segs[segs.length - 1] ?? "";
  const destName = dest.replace(/[/\\]+$/, "").split(/[/\\]/).pop() ?? "";
  const name = checkoutRepoName(url) || destName;
  return last && last !== name && name ? `${name}/${last}` : name || "新的工作副本";
}

/**
 * Merge a `wc-status-delta` into a status list: `full` replaces it; otherwise upserted items
 * overwrite or join (the list stays ordered by path, as svn status gives it) and removed paths go.
 */
export function mergeDelta(items: SvnStatus[], d: { upsert: SvnStatus[]; remove: string[]; full: boolean }): SvnStatus[] {
  if (d.full) return d.upsert;
  const gone = new Set(d.remove);
  const fresh = new Map(d.upsert.map((s) => [s.path, s]));
  const out: SvnStatus[] = [];
  for (const s of items) {
    if (gone.has(s.path)) continue;
    const next = fresh.get(s.path);
    if (next) fresh.delete(s.path);
    out.push(next ?? s);
  }
  if (fresh.size === 0) return out;
  out.push(...fresh.values());
  return out.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

/** Text for the "new on the server" notice: versions and, when known and non-zero, the files an update changes. */
export function incomingTitle(versions: number, files?: number): string {
  return files ? `服务器有 ${versions} 个新版本，更新会改动 ${files} 个文件` : `服务器有 ${versions} 个新版本`;
}
