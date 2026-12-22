// The rules of the new-commit notifications: what to ask, what counts as new, whose commits, how to
// word it. No electron imports and only erasable TypeScript: tested with plain node, and the demo runs it.
import type { IncomingItem, NotifyPrefs } from "../src/api/notifyTypes";
import { listText } from "../src/i18n/format.ts";
import { t } from "../src/i18n/core.ts";

export const POLL_MS = 5 * 60_000;
const MAX_BACKOFF_MS = 60 * 60_000;
/** A timer may fire a little early. */
const SLACK_MS = 5_000;
const MAX_OWN = 200;
const MAX_OWN_KEYS = 500;

export interface Commit {
  revision: number;
  author: string;
  date: string;
  message: string;
  changed_paths: { path: string }[];
}

export interface NotifyWc {
  path: string;
  name: string;
  error?: unknown;
}

export interface NotifyState {
  /** Per working copy: the newest revision already told about (or there when watching began). */
  marks: Record<string, { url: string; rev: number }>;
  /** Revisions committed by this app, per repository root (commits) or per URL that was changed (repository operations). */
  own: Record<string, number[]>;
}

export interface Backoff {
  fails: number;
  nextAt: number;
}

export interface NotifyIo {
  /** Local only; null when the working copy cannot be read. */
  info(path: string): Promise<{ url: string; root: string; revision: number } | null>;
  /** Asks the server; throws when it cannot. */
  incoming(path: string): Promise<Commit[]>;
  /** Files changed here, relative to the working copy. */
  changed(path: string): Promise<string[]>;
  accounts(): Promise<{ server: string; username: string }[]>;
  /** Being updated or committed right now. */
  busy(path: string): boolean;
  /** This app is changing this repository on the server right now. */
  editing(root: string): boolean;
  now(): number;
}

/** 5, 10, 20, 40, 60, 60 ... minutes after the 1st, 2nd, ... failure in a row. */
export function backoffMs(fails: number): number {
  return Math.min(MAX_BACKOFF_MS, POLL_MS * 2 ** Math.max(0, fails - 1));
}

export function watched<T extends NotifyWc>(list: T[], prefs: NotifyPrefs): T[] {
  return prefs.enabled ? list.filter((w) => !w.error && !prefs.off.includes(w.path)) : [];
}

export function mergeNotifyPrefs(base: NotifyPrefs, raw: unknown): NotifyPrefs {
  const next = { ...base, off: [...base.off] };
  if (!raw || typeof raw !== "object") return next;
  const r = raw as Record<string, unknown>;
  if (typeof r.enabled === "boolean") next.enabled = r.enabled;
  if (typeof r.only_overlap === "boolean") next.only_overlap = r.only_overlap;
  if (Array.isArray(r.off)) next.off = r.off.filter((p): p is string => typeof p === "string");
  return next;
}

export function parseState(raw: unknown): NotifyState {
  const r = (raw && typeof raw === "object" ? raw : {}) as Partial<NotifyState>;
  return { marks: r.marks && typeof r.marks === "object" ? r.marks : {}, own: r.own && typeof r.own === "object" ? r.own : {} };
}

export function addOwn(state: NotifyState, key: string, revision: number): void {
  const list = state.own[key] ?? [];
  delete state.own[key]; // the key used last goes to the end
  state.own[key] = list.includes(revision) ? list : [...list, revision].slice(-MAX_OWN);
  for (const old of Object.keys(state.own).slice(0, -MAX_OWN_KEYS)) delete state.own[old];
}

/** One spelling per address: host in lower case, default port written out, path decoded, no trailing slash. */
function addressKey(address: string): string {
  try {
    const u = new URL(address);
    const server = u.protocol === "file:" ? `file://${u.host}` : serverOf(address);
    if (!server) return "";
    let path = u.pathname;
    try {
      path = decodeURIComponent(path);
    } catch {
      /* kept as it is */
    }
    return server + path.replace(/\/+$/, "");
  } catch {
    return "";
  }
}

/** `url` is the repository root or somewhere below it. */
export function inRepo(url: string, root: string): boolean {
  const u = addressKey(url);
  const r = addressKey(root);
  return !!u && !!r && (u === r || u.startsWith(`${r}/`));
}

export function ownRevisions(state: NotifyState, root: string): Set<number> {
  return new Set(Object.entries(state.own).filter(([key]) => key === root || inRepo(key, root)).flatMap(([, list]) => list));
}

/** The methods that commit straight to the server, and where each says what it changes. */
const EDITS: Record<string, (p: Record<string, unknown>) => unknown> = {
  repo_mkdir: (p) => p.url,
  repo_restore_deleted: (p) => p.url,
  svn_import: (p) => p.url,
  repo_delete: (p) => (Array.isArray(p.urls) ? p.urls[0] : null),
  repo_move: (p) => p.dest,
  repo_copy: (p) => p.dest,
  branch_create: (p) => p.toUrl,
};

const has = (o: object, key: string) => Object.prototype.hasOwnProperty.call(o, key);

/** The URL a repository operation changes; null for every other method. */
export function editedUrl(method: string, params: object): string | null {
  const url = has(EDITS, method) ? EDITS[method](params as Record<string, unknown>) : null;
  return typeof url === "string" ? url : null;
}

/** The revision this app made with a call; updates also answer with a revision, which is not ours. */
export function madeRevision(method: string, result: unknown): number | null {
  if (method !== "svn_commit" && !has(EDITS, method)) return null;
  const revision = (result as { revision?: unknown } | null)?.revision;
  return typeof revision === "number" ? revision : null;
}

/** Scheme, host and port of an address or of the address in an svn realm; "" when it has none. */
export function serverOf(address: string): string {
  try {
    const u = new URL(address.replace(/^<|>.*$/g, ""));
    const scheme = u.protocol.replace(":", "").toLowerCase();
    if (!u.hostname) return "";
    const port = u.port || ({ svn: "3690", http: "80", https: "443" } as Record<string, string>)[scheme] || "";
    return `${scheme}://${u.hostname.toLowerCase()}:${port}`;
  } catch {
    return "";
  }
}

/** The user name of this server, when exactly one is saved for it; "" means it cannot be told. */
export function onlyAccount(url: string, accounts: { server: string; username: string }[]): string {
  const server = serverOf(url);
  if (!server) return "";
  const names = new Set(accounts.filter((a) => serverOf(a.server) === server).map((a) => a.username));
  return names.size === 1 ? [...names][0] : "";
}

/** Which of the files changed here a commit changes too. */
export function overlapOf(commit: Commit, url: string, root: string, changed: string[]): string[] {
  let base = url.replace(/\/+$/, "").slice(root.replace(/\/+$/, "").length);
  try {
    base = decodeURIComponent(base);
  } catch {
    /* kept as it is */
  }
  const local = new Set(changed.map((p) => p.replace(/\\/g, "/")));
  return commit.changed_paths.filter((c) => c.path.startsWith(`${base}/`)).map((c) => c.path.slice(base.length + 1)).filter((p) => local.has(p));
}

/**
 * One poll. Asks each repository address once, returns what is new from other people, and moves the
 * marks in `state` forward. A working copy without a mark only gets one: what is already there is not news.
 */
export async function runRound(wcs: NotifyWc[], prefs: NotifyPrefs, state: NotifyState, backoff: Map<string, Backoff>, io: NotifyIo, opts: { force?: boolean } = {}): Promise<IncomingItem[]> {
  const active = watched(wcs, prefs);
  const paths = new Set(active.map((w) => w.path));
  for (const p of Object.keys(state.marks)) if (!paths.has(p)) delete state.marks[p];

  const groups = new Map<string, { wc: NotifyWc; root: string; revision: number }[]>();
  for (const wc of active) {
    if (io.busy(wc.path)) continue;
    const info = await io.info(wc.path);
    if (!info) continue;
    const url = info.url.replace(/\/+$/, "");
    const members = groups.get(url) ?? [];
    members.push({ wc, root: info.root, revision: info.revision });
    groups.set(url, members);
  }

  const items: IncomingItem[] = [];
  let accounts: { server: string; username: string }[] | null = null;
  for (const [url, members] of groups) {
    const wait = backoff.get(url);
    if (wait && !opts.force && io.now() < wait.nextAt - SLACK_MS) continue;
    // The copy that is furthest behind sees every commit the others could miss.
    const lead = members.reduce((a, b) => (b.revision < a.revision ? b : a));
    let commits: Commit[];
    try {
      commits = await io.incoming(lead.wc.path);
    } catch {
      const fails = (wait?.fails ?? 0) + 1;
      backoff.set(url, { fails, nextAt: io.now() + backoffMs(fails) });
      continue;
    }
    backoff.delete(url);
    if (commits.length) accounts ??= await io.accounts().catch(() => []);
    // A write of this app that is still running may already be on the server without its number being
    // noted yet: leave the marks, the next round sees it. Nothing is awaited from here to reading `own`.
    if (io.editing(lead.root) || members.some((m) => io.busy(m.wc.path))) continue;
    const head = commits.reduce((n, c) => Math.max(n, c.revision), 0);
    const fresh = new Map<number, Commit>();
    for (const m of members) {
      const mark = state.marks[m.wc.path];
      const known = mark?.url === url;
      if (known) for (const c of commits) if (c.revision > mark.rev) fresh.set(c.revision, c);
      state.marks[m.wc.path] = { url, rev: Math.max(known ? mark.rev : m.revision, head) };
    }
    if (!fresh.size) continue;
    const me = onlyAccount(url, accounts ?? []);
    const own = ownRevisions(state, lead.root);
    const others = [...fresh.values()].filter((c) => !own.has(c.revision) && !(me && c.author === me)).sort((a, b) => b.revision - a.revision);
    if (!others.length) continue;
    // The copy to name: the first one with changes these commits touch, else the one asked through.
    let target = lead;
    let hits: { c: Commit; files: string[] }[] = [];
    for (const m of [lead, ...members.filter((x) => x !== lead)]) {
      const changed = await io.changed(m.wc.path).catch(() => []);
      hits = others.map((c) => ({ c, files: overlapOf(c, url, m.root, changed) })).filter((h) => h.files.length);
      if (hits.length) {
        target = m;
        break;
      }
    }
    if (prefs.only_overlap && !hits.length) continue;
    const newest = others[0];
    items.push({
      key: url,
      path: target.wc.path,
      name: target.wc.name,
      count: others.length,
      author: newest.author,
      revision: newest.revision,
      date: newest.date,
      message: newest.message,
      overlap: [...new Set(hits.flatMap((h) => h.files))],
      overlapBy: hits.length ? { author: hits[0].c.author, revision: hits[0].c.revision, message: hits[0].c.message } : null,
    });
  }
  return items;
}

/** A card or notification still on screen takes in what arrived since. */
export function addUp(old: IncomingItem | undefined, next: IncomingItem): IncomingItem {
  if (!old) return next;
  return { ...next, count: old.count + next.count, overlap: [...new Set([...next.overlap, ...old.overlap])], overlapBy: next.overlapBy ?? old.overlapBy };
}

/** Overlapping ones first, then by number of commits. */
export function byPriority(items: IncomingItem[]): IncomingItem[] {
  return [...items].sort((a, b) => Number(b.overlap.length > 0) - Number(a.overlap.length > 0) || b.count - a.count);
}

const cut = (text: string, max: number): string => {
  const chars = [...text];
  return chars.length > max ? `${chars.slice(0, max).join("")}…` : text;
};
/** First line with text, spaces squeezed, at most 60 characters. */
export const firstLine = (message: string): string => cut((message.split("\n").find((l) => l.trim()) ?? "").replace(/\s+/g, " ").trim(), 60);

export interface SystemNote {
  /** One per repository: a newer one replaces it. */
  tag: string;
  title: string;
  body: string;
  path: string;
  revision: number;
}

function noteOf(item: IncomingItem): SystemNote {
  const hit = item.overlapBy;
  const name = cut(item.name, 20);
  const n = item.count;
  const title = hit ? t("{name} 有 {n} 个新提交（涉及你改过的文件）", { name, n }) : t("{name} 有 {n} 个新提交", { name, n });
  let body: string;
  if (hit) {
    const file = item.overlap[0].split("/").pop() ?? item.overlap[0];
    const message = firstLine(hit.message);
    body = message ? t("{author} 改到了 {file}：{message}", { author: hit.author, file, message }) : t("{author} 改到了 {file}（r{revision}，无提交说明）", { author: hit.author, file, revision: hit.revision });
  } else {
    const message = firstLine(item.message);
    const many = item.count > 1;
    const { author, revision } = item;
    if (message) body = many ? t("最新由 {author} 提交：{message}", { author, message }) : t("{author}：{message}", { author, message });
    else body = many ? t("最新由 {author} 提交 r{revision}（无提交说明）", { author, revision }) : t("{author} 提交了 r{revision}（无提交说明）", { author, revision });
  }
  return { tag: item.key, title, body, path: item.path, revision: item.revision };
}

/** Up to 3 repositories get their own notification; the rest share a fourth. */
export function systemNotes(items: IncomingItem[]): SystemNote[] {
  const sorted = byPriority(items);
  if (sorted.length <= 3) return sorted.map(noteOf);
  const rest = sorted.slice(3);
  const total = rest.reduce((n, i) => n + i.count, 0);
  const names = listText(rest.slice(0, 2).map((i) => cut(i.name, 20)));
  return [
    ...sorted.slice(0, 3).map(noteOf),
    {
      tag: "more",
      title: t("另有 {n} 个工作副本也有新提交", { n: rest.length }),
      body: rest.length > 2 ? t("{names} 等共 {total} 条，点击查看", { names, total }) : t("{names}共 {total} 条，点击查看", { names, total }),
      path: rest[0].path,
      revision: rest[0].revision,
    },
  ];
}
