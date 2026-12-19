import type { BranchItem, RefKind } from "../api/types";

/** A trunk / branch / tag as the UI names it. */
export interface RefName {
  kind: RefKind;
  /** "trunk", "release-3.9", "v3.8.2"; the path inside the repository for kind "other". */
  name: string;
  /** "trunk", "branches/release-3.9", "tags/v3.8.2". */
  full: string;
  /** "branches/", "tags/" or "". */
  pre: string;
}

/** Find the last trunk / branches/x / tags/x segment of a URL or of the workspace `branch` field. */
export function refOf(url: string | null | undefined): RefName {
  const s = (url ?? "").replace(/\/+$/, "");
  const re = /(?:^|\/)(trunk|branches\/[^/]+|tags\/[^/]+)(?=\/|$)/g;
  let last: RegExpExecArray | null = null;
  for (let m = re.exec(s); m; m = re.exec(s)) last = m;
  if (!last) return { kind: "other", name: s.split("/").pop() ?? s, full: s, pre: "" };
  const full = last[1];
  if (full === "trunk") return { kind: "trunk", name: "trunk", full, pre: "" };
  const [pre, name] = full.split("/");
  return { kind: pre === "tags" ? "tag" : "branch", name, full, pre: `${pre}/` };
}

export const refOfItem = (b: BranchItem): RefName => refOf(b.url);

/** "11月28日" style date for the branch list. */
export function monthDay(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${d.getMonth() + 1}月${d.getDate()}日`;
}

/** Characters svn paths used for branch names must not contain (matches the backend rule). */
export const BAD_NAME = /[\s\\:*?"<>|]/;

/** Local time "12月15日" for a log date. */
export function logDay(iso: string): string {
  return monthDay(iso);
}
