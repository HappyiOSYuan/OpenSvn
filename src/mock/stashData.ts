// Change groups and stashes for demo mode. Rules follow the backend (changelist.rs, snapshot/stash.rs):
// names are trimmed, 1-64 characters and unique; directories and untracked files cannot be grouped;
// a stash takes M / A / D (and untracked files when asked) and leaves conflicts, missing items and directories.
import type {
  ChangelistAddResult,
  ChangelistInfo,
  CommandError,
  DiffFile,
  RestoreFileResult,
  StashApplyResult,
  StashDetail,
  StashFile,
  StashSaveResult,
  StashSkipped,
  StashSummary,
  SvnStatus,
} from "../api/types";
import * as fx from "./fixtures";

export interface MockStash extends StashDetail {}

const fail = (kind: CommandError["kind"], message: string): never => {
  throw { kind, code: null, message } satisfies CommandError;
};

function at(h: number, m: number, daysAgo = 0): number {
  const d = new Date(fx.refNow());
  d.setDate(d.getDate() - daysAgo);
  d.setHours(h, m, 0, 0);
  return d.getTime();
}

const sizeOf = (x: SvnStatus) => (x as SvnStatus & { size?: number }).size ?? 12_000;

/** The stash from the design: yesterday 19:06, local config for integration testing. */
export function sampleStashes(): MockStash[] {
  const files: StashFile[] = [
    ["src/main/resources/application-dev.yml", "modified", "write", 3_400],
    ["src/main/resources/logback-spring.xml", "modified", "write", 2_100],
    ["src/test/java/settlement/mock/MockPaymentChannel.java", "unversioned", "write_untracked", 4_096],
  ].map(([path, status, action, size]) => ({
    path: path as string,
    node: "file",
    status_before: status as string,
    history: false,
    restore_action: action as StashFile["restore_action"],
    size: size as number,
    changelist: null,
    base_rev: status === "unversioned" ? null : 4821,
    collides: false,
    collide_reason: null,
    changed_at: null,
    exists_now: false,
    current_stats: null,
  }));
  return [stash("st1", "联调用的本地配置", at(19, 6, 1), 4821, files, true)];
}

function stash(id: string, name: string, created_at: number, base_rev: number, files: StashFile[], include_untracked: boolean): MockStash {
  const groups: string[] = [];
  for (const f of files) if (f.changelist && !groups.includes(f.changelist)) groups.push(f.changelist);
  return {
    id,
    name,
    created_at,
    base_rev,
    files_count: files.length,
    bytes: files.reduce((sum, f) => sum + f.size, 0),
    include_untracked,
    groups,
    paths: files.map((f) => f.path),
    files,
  };
}

export function summaryOf(s: MockStash): StashSummary {
  const { files: _files, ...summary } = s;
  return summary;
}

/** The stash with the collisions against the current statuses filled in. */
export function detailOf(s: MockStash, status: SvnStatus[]): MockStash {
  const files = s.files.map((f) => {
    const now = status.find((x) => x.path === f.path);
    const changed = f.status_before === "unversioned" ? !!now : !!now && (f.status_before !== "deleted" || now.status_code !== "deleted");
    return {
      ...f,
      collides: changed,
      collide_reason: changed ? ("changed_now" as const) : null,
      changed_at: changed ? at(15, 58) : null,
      exists_now: !!now,
      current_stats: changed && f.status_before !== "unversioned" ? { added: 1, removed: 1 } : null,
    };
  });
  return { ...s, files };
}

export function previewOf(s: MockStash, file: string, mode: "then" | "current"): DiffFile {
  const f = s.files.find((x) => x.path === file);
  if (!f) fail("other", `快照里没有 ${file}`);
  if (mode === "current") return fx.genDiff(file, 4, 1);
  return fx.genDiff(file, 6, 2, f!.status_before === "unversioned" || f!.status_before === "added");
}

// ---- change groups ---------------------------------------------------------------

export function validateName(raw: string): string {
  const name = raw.trim();
  if (!name) fail("other", "分组名不能为空");
  if ([...name].length > 64) fail("other", "分组名不能超过 64 个字符");
  return name;
}

export function groupList(status: SvnStatus[], empty: string[]): ChangelistInfo[] {
  const out: ChangelistInfo[] = [];
  for (const x of status) {
    if (!x.changelist) continue;
    const g = out.find((o) => o.name === x.changelist);
    if (g) {
      g.count += 1;
      g.total += 1;
    } else out.push({ name: x.changelist, count: 1, total: 1, local_only: false });
  }
  for (const name of empty) if (!out.some((o) => o.name === name)) out.push({ name, count: 0, total: 0, local_only: true });
  return out;
}

export function addToGroup(status: SvnStatus[], empty: string[], rawName: string, files: string[]): ChangelistAddResult {
  const name = validateName(rawName);
  const added: string[] = [];
  const skipped: ChangelistAddResult["skipped"] = [];
  const moved: ChangelistAddResult["moved"] = [];
  for (const path of files) {
    const entry = status.find((x) => x.path === path);
    if (status.some((x) => x.path.startsWith(`${path}/`))) skipped.push({ path, reason: "directory" });
    else if (!entry || entry.status_code === "unversioned") skipped.push({ path, reason: "unversioned" });
    else {
      if (entry.changelist && entry.changelist !== name) moved.push({ path, from: entry.changelist });
      entry.changelist = name;
      added.push(path);
    }
  }
  if (added.length) {
    const i = empty.indexOf(name);
    if (i >= 0) empty.splice(i, 1);
    keepIfEmpty(status, empty, moved.map((m) => m.from));
  }
  return { name, added, skipped, moved };
}

export function keepIfEmpty(status: SvnStatus[], empty: string[], names: string[]) {
  for (const n of names) if (!status.some((x) => x.changelist === n) && !empty.includes(n)) empty.push(n);
}

export function createGroup(status: SvnStatus[], empty: string[], raw: string): string {
  const name = validateName(raw);
  if (groupList(status, empty).some((g) => g.name === name)) fail("duplicate_name", `已经有叫「${name}」的分组`);
  empty.push(name);
  return name;
}

export function renameGroup(status: SvnStatus[], empty: string[], oldName: string, raw: string) {
  const name = validateName(raw);
  const groups = groupList(status, empty);
  if (!groups.some((g) => g.name === oldName)) fail("other", `找不到分组「${oldName}」`);
  if (name === oldName) return { name, moved: 0 };
  if (groups.some((g) => g.name === name)) fail("duplicate_name", `已经有叫「${name}」的分组`);
  let moved = 0;
  for (const x of status) {
    if (x.changelist === oldName) {
      x.changelist = name;
      moved += 1;
    }
  }
  const i = empty.indexOf(oldName);
  if (i >= 0) empty[i] = name;
  return { name, moved };
}

export function deleteGroup(status: SvnStatus[], empty: string[], name: string) {
  if (!groupList(status, empty).some((g) => g.name === name)) fail("other", `找不到分组「${name}」`);
  let removed = 0;
  for (const x of status) {
    if (x.changelist === name) {
      x.changelist = null;
      removed += 1;
    }
  }
  const i = empty.indexOf(name);
  if (i >= 0) empty.splice(i, 1);
  return { removed };
}

// ---- stash ----------------------------------------------------------------------------

/** Take the stashable entries out of `status`; returns the stash, the entries it holds and what was left alone. */
export function saveStash(status: SvnStatus[], empty: string[], id: string, rawName: string, files: string[], includeUntracked: boolean, baseRev: number) {
  const skipped: StashSkipped[] = [];
  const taken: SvnStatus[] = [];
  for (const path of files) {
    const x = status.find((s) => s.path === path);
    if (!x) skipped.push({ path, reason: "unchanged" });
    else if (x.status_code === "unversioned") (includeUntracked ? taken : (skipped.push({ path, reason: "unversioned" }), [])).push(x);
    else if (x.status_code === "conflicted" || x.conflict_kind) skipped.push({ path, reason: "conflicted" });
    else if (x.status_code === "missing") skipped.push({ path, reason: "missing" });
    else if (["modified", "added", "deleted", "replaced"].includes(x.status_code)) taken.push(x);
    else skipped.push({ path, reason: "unchanged" });
  }
  if (!taken.length) fail("other", "没有可以贮藏的改动");
  const d = new Date(fx.refNow());
  const pad = (n: number) => String(n).padStart(2, "0");
  const name = rawName.trim() || `贮藏 ${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const entries: StashFile[] = taken.map((x) => ({
    path: x.path,
    node: "file",
    status_before: x.status_code,
    history: x.history,
    restore_action: x.status_code === "unversioned" ? "write_untracked" : x.status_code === "added" ? "write_add" : x.status_code === "deleted" ? "delete" : "write",
    size: sizeOf(x),
    changelist: x.changelist,
    base_rev: x.status_code === "unversioned" || x.status_code === "added" ? null : baseRev,
    collides: false,
    collide_reason: null,
    changed_at: null,
    exists_now: false,
    current_stats: null,
  }));
  const groups = [...new Set(taken.map((x) => x.changelist).filter((g): g is string => !!g))];
  for (const x of taken) status.splice(status.indexOf(x), 1);
  keepIfEmpty(status, empty, groups);
  const stashed = stash(id, name, Date.now(), baseRev, entries, includeUntracked);
  const result: StashSaveResult = { id, name, stashed: entries.length, skipped };
  return { stash: stashed, taken, result };
}

/** Write files back into `status`; mutates `s` when `drop`. Returns the result and whether the stash is gone. */
export function applyStash(s: MockStash, status: SvnStatus[], empty: string[], taken: SvnStatus[], files: string[], choices: Record<string, string>, drop: boolean): StashApplyResult {
  const wanted = files.length ? files : s.files.map((f) => f.path);
  const detail = detailOf(s, status);
  const results: RestoreFileResult[] = wanted.map((path) => {
    const f = detail.files.find((x) => x.path === path);
    if (!f) return { path, status: "failed", message: `快照里没有 ${path}` };
    if (f.collides && choices[path] !== "overwrite") return { path, status: "kept", message: null };
    return { path, status: "restored", message: null };
  });
  const overwrote = results.some((r) => r.status === "restored" && detail.files.find((x) => x.path === r.path)?.collides);
  for (const r of results.filter((x) => x.status === "restored")) {
    const original = taken.find((x) => x.path === r.path);
    if (!original) continue;
    const at = status.findIndex((x) => x.path === r.path);
    if (at >= 0) status.splice(at, 1);
    status.push({ ...original });
    if (original.changelist) {
      const i = empty.indexOf(original.changelist);
      if (i >= 0) empty.splice(i, 1);
    }
  }
  const count = (st: string) => results.filter((r) => r.status === st).length;
  let remaining = s.files.length;
  let dropped = false;
  if (drop && count("restored") > 0) {
    const gone = new Set(results.filter((r) => r.status === "restored").map((r) => r.path));
    s.files = s.files.filter((f) => !gone.has(f.path));
    s.paths = s.files.map((f) => f.path);
    s.files_count = s.files.length;
    s.bytes = s.files.reduce((sum, f) => sum + f.size, 0);
    remaining = s.files.length;
    dropped = remaining === 0;
  }
  return {
    files: results,
    restored: count("restored"),
    kept: count("kept"),
    failed: count("failed"),
    cancelled: false,
    new_snapshot_id: overwrote ? `s${Date.now()}` : null,
    dropped,
    remaining,
  };
}
