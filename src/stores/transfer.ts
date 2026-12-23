import { defineStore } from "pinia";
import { computed, markRaw, ref } from "vue";
import { onTransfer, svnCancel } from "../api/svn";
import type { TransferEvent, TransferPlanFile, TransferProgress } from "../api/types";
import { splitPath } from "../utils/wc";
import { treeCompare } from "../utils/transfer";

/**
 * Transfer progress of commit / update / checkout (handoff transfer, section 6).
 *
 * The callers say when an operation starts and how it ends (`begin`, `finish`, `fail`, `cancelled`);
 * everything in between comes from the backend's `svn-transfer` events. A session keeps its plan,
 * the state of every file and the numbers, and stays in memory after the end so the result can be
 * looked at again (panel, command log). Rows live in a plain array (5000 rows must not become
 * 5000 reactive objects); `tick` says "something in the rows changed".
 */
export type XfOp = "commit" | "update" | "checkout";
/** commit: prep upload write | update: scan run | end states: done fail cancelled stopped */
export type XfPhase = "prep" | "upload" | "write" | "scan" | "run" | "done" | "fail" | "cancelled" | "stopped";
export type RowState = "wait" | "run" | "done" | "conf" | "fail" | "skip";

export interface XfRow {
  path: string;
  name: string;
  dir: string;
  /** A add, M modify, D delete, R replace (commit and update); U, G, C only in an update. */
  act: string;
  size: number | null;
  bin: boolean;
  isDir: boolean;
  /** File content goes over the wire. */
  content: boolean;
  st: RowState;
  /** Progress of the running row, 0..1. */
  p: number;
  /** Position in the plan (the event `index`). */
  planIdx: number;
  /** When the row finished (the list flashes it for a moment). */
  doneAt: number;
}

export interface XfSession {
  id: string;
  op: XfOp;
  wcPath: string | null;
  wcName: string;
  branch: string;
  /** Commit message first line, shown under the title. */
  subtitle: string;
  phase: XfPhase;
  /** Unused: the commit page decides itself whether it shows the list and card. */
  inline: boolean;
  rows: XfRow[];
  hasPlan: boolean;
  bytesTotal: number | null;
  /** Bytes the backend has confirmed. */
  bytesDone: number;
  /** What the screen shows: confirmed plus the guess between two events, never going back. */
  bytesShown: number;
  filesDone: number;
  filesTotal: number | null;
  /** Commit: the "prepare" step count while svn lists files. */
  scanN: number;
  curPath: string;
  startedAt: number;
  endedAt: number | null;
  /** When the confirmed numbers last moved. */
  advancedAt: number;
  firstBytesAt: number | null;
  speed: number | null;
  revision: number | null;
  fromRev: number | null;
  toRev: number | null;
  conflicts: string[];
  snapshotId: string | null;
  error: string;
  stopAt: number;
  confirm: boolean;
  cancelling: boolean;
  /** Row order of a commit as svn listed them (rows that send content). */
  order: XfRow[];
  /** The pod entry that carries the busy state while it runs. */
  podId: string;
  dismissed: boolean;
  retry: (() => void) | null;
  /** Command log link: the verb and a time window. */
  resultsIn: string;
}

let seq = 0;
const SEND_PHASES: XfPhase[] = ["upload", "run"];
const ACTIVE: XfPhase[] = ["prep", "upload", "write", "scan", "run"];

export const isActive = (s: XfSession) => ACTIVE.includes(s.phase);

function actOf(action: string): string {
  return { add: "A", modify: "M", delete: "D", replace: "R" }[action] ?? "M";
}

function rowOf(f: TransferPlanFile, i: number, op: XfOp): XfRow {
  const { name, dir } = splitPath(f.path);
  const isDir = f.dir;
  return {
    path: f.path,
    name: isDir ? (name || f.path) + "/" : name,
    dir: dir.replace(/\/$/, ""),
    act: op === "update" && f.action === "modify" ? "U" : actOf(f.action),
    size: f.size,
    bin: !!f.bin,
    isDir,
    content: !isDir && f.action !== "delete" && f.size !== null,
    st: "wait",
    p: 0,
    planIdx: i,
    doneAt: 0,
  };
}

export const useTransferStore = defineStore("transfer", () => {
  const sessions = ref<Record<string, XfSession>>({});
  /** Bumped when rows or numbers change inside a session (rows are not reactive). */
  const tick = ref(0);
  const now = ref(Date.now());
  /** Newest session per working copy; checkouts under the key "checkout". */
  const latestBy = ref<Record<string, string>>({});
  const activeBy: Record<string, string | undefined> = {};
  /** The session whose panel is open. */
  const panelId = ref<string | null>(null);
  /** Screenshots and tests: no clock, no estimates. */
  const frozen = ref(false);
  const maps = new Map<string, Map<string, XfRow>>();
  const planRows = new Map<string, XfRow[]>();

  const keyOf = (s: { wcPath: string | null; op: XfOp }) => (s.op === "checkout" || !s.wcPath ? "checkout" : s.wcPath);

  // ---- starting and ending ----
  function begin(o: { op: XfOp; wcPath: string | null; wcName?: string; branch?: string; subtitle?: string; inline?: boolean; podId?: string; retry?: () => void; fromRev?: number | null; toRev?: number | null }): string {
    const id = `xf-${++seq}`;
    const t = Date.now();
    const s: XfSession = {
      id,
      op: o.op,
      wcPath: o.wcPath,
      wcName: o.wcName ?? "",
      branch: o.branch ?? "",
      subtitle: o.subtitle ?? "",
      phase: o.op === "commit" ? "prep" : o.op === "update" ? "scan" : "run",
      inline: !!o.inline,
      rows: [],
      hasPlan: false,
      bytesTotal: null,
      bytesDone: 0,
      bytesShown: 0,
      filesDone: 0,
      filesTotal: null,
      scanN: 0,
      curPath: "",
      startedAt: t,
      endedAt: null,
      advancedAt: t,
      firstBytesAt: null,
      speed: null,
      revision: null,
      fromRev: o.fromRev ?? null,
      toRev: o.toRev ?? null,
      conflicts: [],
      snapshotId: null,
      error: "",
      stopAt: 0,
      confirm: false,
      cancelling: false,
      order: [],
      podId: o.podId ?? "",
      dismissed: false,
      retry: o.retry ?? null,
      resultsIn: o.op,
    };
    s.rows = markRaw([]);
    s.order = markRaw([]);
    sessions.value[id] = s;
    const k = keyOf(s);
    const old = latestBy.value[k];
    if (old && sessions.value[old] && !isActive(sessions.value[old])) sessions.value[old].dismissed = true;
    latestBy.value[k] = id;
    activeBy[o.op] = id;
    startClock();
    return id;
  }

  const get = (id: string | null | undefined) => (id ? sessions.value[id] ?? null : null);

  function end(s: XfSession, phase: XfPhase) {
    s.phase = phase;
    s.endedAt = Date.now();
    s.confirm = false;
    s.cancelling = false;
    if (activeBy[s.op] === s.id) activeBy[s.op] = undefined;
    tick.value++;
    stopClockIfIdle();
  }

  /** The operation succeeded. `revision` is what svn said; the files that never got an event count as done. */
  function finish(id: string, o: { revision?: number | null; conflicts?: string[]; snapshotId?: string | null; fromRev?: number | null } = {}) {
    const s = get(id);
    if (!s) return;
    if (o.revision !== undefined) s.revision = o.revision;
    if (o.conflicts) s.conflicts = o.conflicts.map((c) => c.replace(/\\/g, "/"));
    if (o.snapshotId !== undefined) s.snapshotId = o.snapshotId;
    if (o.fromRev !== undefined && o.fromRev !== null) s.fromRev = o.fromRev;
    if (s.op === "update") s.toRev = s.revision ?? s.toRev;
    const bad = new Set(s.conflicts);
    for (const r of s.rows) {
      if (r.st === "wait" || r.st === "run") r.st = bad.has(r.path) ? "conf" : "done";
      else if (bad.has(r.path) && r.st === "done") r.st = "conf";
      r.p = r.st === "done" || r.st === "conf" ? 1 : r.p;
    }
    if (s.bytesTotal !== null) s.bytesShown = s.bytesDone = s.bytesTotal;
    s.filesDone = s.filesTotal ?? s.filesDone;
    s.curPath = "";
    end(s, "done");
  }

  /** The operation failed. `quiet`: somebody else already tells the user (a pod result), so the pod stays out of it. */
  function fail(id: string, message: string, quiet = false) {
    const s = get(id);
    if (!s) return;
    s.error = message;
    if (quiet) s.dismissed = true;
    for (const r of s.rows) if (r.st === "run") r.st = "fail";
    end(s, "fail");
  }

  /** The commit was stopped (nothing was written) or the update was stopped (what came in stays). */
  function stopped(id: string) {
    const s = get(id);
    if (!s) return;
    if (s.op === "update") {
      s.stopAt = s.rows.filter((r) => r.st === "done" || r.st === "conf").length || s.filesDone;
      for (const r of s.rows) if (r.st === "wait" || r.st === "run") (r.st = "skip"), (r.p = 0);
      // Stopped before anything came in: nothing to say.
      if (s.stopAt === 0) s.dismissed = true;
      end(s, "stopped");
    } else {
      for (const r of s.rows) if (r.st === "run") (r.st = "wait"), (r.p = 0);
      end(s, "cancelled");
    }
  }

  function dismiss(id: string) {
    const s = get(id);
    if (s) s.dismissed = true;
    if (panelId.value === id) panelId.value = null;
  }

  // ---- cancel ----
  function askCancel(id: string) {
    const s = get(id);
    if (s && isActive(s) && s.phase !== "write") s.confirm = true;
  }
  function keep(id: string) {
    const s = get(id);
    if (s) s.confirm = false;
  }
  async function doCancel(id: string) {
    const s = get(id);
    if (!s || !isActive(s)) return;
    s.confirm = false;
    s.cancelling = true;
    try {
      await svnCancel(s.op);
    } catch {
      /* the operation's own promise settles with the result */
    }
  }

  // ---- panel ----
  function openPanel(id: string) {
    panelId.value = id;
  }
  function closePanel() {
    panelId.value = null;
  }

  // ---- events ----
  function sortRows(rows: XfRow[]) {
    rows.sort((a, b) => treeCompare(a.path, b.path));
  }

  function onPlan(s: XfSession, ev: Extract<TransferEvent, { kind: "plan" }>) {
    // A second plan (the commit was asked again after a login) starts the numbers over.
    s.order = markRaw([]);
    s.bytesDone = s.bytesShown = s.filesDone = s.scanN = 0;
    s.speed = null;
    s.firstBytesAt = null;
    s.startedAt = s.hasPlan ? Date.now() : s.startedAt;
    const rows = ev.files.map((f, i) => rowOf(f, i, s.op));
    planRows.set(s.id, rows);
    maps.set(s.id, new Map(rows.map((r) => [r.path, r])));
    // A commit is listed as svn will walk it; an update the way svn walks the tree.
    const shown = rows.slice();
    sortRows(shown);
    s.rows = markRaw(shown);
    s.hasPlan = true;
    s.bytesTotal = ev.bytes_total;
    if (s.op === "update") {
      s.phase = "run";
      s.toRev = ev.target_revision ?? s.toRev;
      s.filesTotal = rows.length;
      if (rows[0]) s.curPath = firstWait(s)?.path ?? "";
    } else s.filesTotal = rows.filter((r) => r.content).length;
    advance(s, 0);
  }

  const firstWait = (s: XfSession) => s.rows.find((r) => r.st === "wait" || r.st === "run");

  /** The confirmed bytes moved to `bytes`. */
  function advance(s: XfSession, bytes: number | null) {
    const t = Date.now();
    if (bytes === null) return;
    if (bytes > s.bytesDone) {
      const dt = (t - s.advancedAt) / 1000;
      if (s.firstBytesAt === null) s.firstBytesAt = s.advancedAt;
      // The sample covers the whole wait since the last move, so a big file does not read as zero.
      if (dt > 0.02) {
        const sample = (bytes - s.bytesDone) / dt;
        s.speed = s.speed === null ? sample : s.speed * 0.8 + sample * 0.2;
      }
      s.bytesDone = bytes;
      s.advancedAt = t;
    }
    if (bytes > s.bytesShown) s.bytesShown = bytes;
  }

  function onCommit(s: XfSession, ev: TransferProgress) {
    const byIdx = planRows.get(s.id);
    if (ev.phase === "prepare") {
      s.phase = "prep";
      s.scanN = ev.files_done;
      s.filesTotal = s.hasPlan ? s.filesTotal : ev.files_total;
      const row = ev.index !== null && ev.index !== undefined ? byIdx?.[ev.index] : undefined;
      if (row) {
        s.curPath = row.path;
        s.order.push(row);
      } else if (ev.path) s.curPath = ev.path;
    } else if (ev.phase === "transmit") {
      if (s.phase === "prep") {
        s.phase = "upload";
        s.advancedAt = Date.now();
        // The prepare events are throttled, so the order svn reported may be incomplete: then the plan's tree order stands in.
        if (s.hasPlan && s.order.length < s.rows.length) s.order = s.rows.slice();
        // From now on rows are listed in the order svn reported them.
        if (s.order.length) {
          const rank = new Map(s.order.map((r, i) => [r, i]));
          s.rows.sort((a, b) => (rank.get(a) ?? 1e9) - (rank.get(b) ?? 1e9));
        }
      }
      const content = s.order.filter((r) => r.content);
      const k = ev.files_done;
      s.filesDone = k;
      s.filesTotal = content.length || ev.files_total;
      content.forEach((r, i) => {
        if (i < k) {
          if (r.st !== "done") r.doneAt = Date.now();
          (r.st = "done"), (r.p = 1);
        } else if (i === k) r.st = "run";
        else r.st = "wait";
      });
      for (const r of s.order) if (!r.content) r.st = "done";
      const cur = content[k];
      s.curPath = cur?.path ?? ev.path ?? "";
      advance(s, ev.bytes_done);
    } else if (ev.phase === "finalize") {
      s.phase = "write";
      for (const r of s.rows) {
        if (r.st !== "fail") (r.st = "done"), (r.p = 1);
      }
      s.filesDone = s.filesTotal ?? s.filesDone;
      s.curPath = "";
      if (s.bytesTotal !== null) advance(s, s.bytesTotal);
      s.bytesShown = s.bytesDone;
    } else if (ev.phase === "done") {
      s.revision = ev.revision ?? s.revision;
    }
  }

  function onUpdate(s: XfSession, ev: TransferProgress) {
    if (ev.phase === "fetch") {
      if (s.phase === "scan") s.phase = "run";
      const byIdx = planRows.get(s.id);
      let row = ev.index !== null && ev.index !== undefined ? byIdx?.[ev.index] : undefined;
      const act = ev.action ?? "U";
      if (!row && ev.path) {
        // svn reported a file that was not in the plan: it joins the list.
        const { name, dir } = splitPath(ev.path);
        row = { path: ev.path, name, dir: dir.replace(/\/$/, ""), act, size: null, bin: false, isDir: false, content: true, st: "wait", p: 0, planIdx: -1, doneAt: 0 };
        s.rows.push(row);
      }
      if (row) {
        row.act = act === "tree-conflict" ? "C" : act;
        row.st = act === "C" || act === "tree-conflict" ? "conf" : "done";
        row.p = 1;
        row.doneAt = Date.now();
      }
      s.filesDone = ev.files_done;
      s.filesTotal = ev.files_total ?? s.filesTotal;
      advance(s, ev.bytes_done);
      const next = firstWait(s);
      if (next) next.st = "run";
      s.curPath = next?.path ?? ev.path ?? "";
    } else if (ev.phase === "done") {
      s.revision = ev.revision ?? s.revision;
      if (ev.conflicts) s.conflicts = ev.conflicts;
    }
  }

  function onCheckout(s: XfSession, ev: TransferProgress) {
    s.filesDone = ev.files_done;
    if (ev.path) s.curPath = ev.path;
  }

  function onEvent(ev: TransferEvent) {
    const id = activeBy[ev.op];
    const s = get(id);
    if (!s || !isActive(s)) return;
    if (ev.kind === "plan") onPlan(s, ev);
    else if (s.op === "commit") onCommit(s, ev);
    else if (s.op === "update") onUpdate(s, ev);
    else onCheckout(s, ev);
    tick.value++;
  }

  let off: (() => void) | null = null;
  let listening = false;
  /** Subscribe once (the app calls this at start). */
  async function listen() {
    if (listening) return;
    listening = true;
    try {
      off = await onTransfer(onEvent);
    } catch {
      listening = false;
    }
  }
  function stopListening() {
    off?.();
    off = null;
    listening = false;
  }

  // ---- clock: speed and the guess between two events ----
  let timer = 0;
  function startClock() {
    if (timer || frozen.value) return;
    timer = window.setInterval(onTick, 100);
  }
  function stopClockIfIdle() {
    if (timer && !Object.values(sessions.value).some(isActive)) {
      window.clearInterval(timer);
      timer = 0;
    }
  }
  function onTick() {
    if (frozen.value) return;
    now.value = Date.now();
    for (const s of Object.values(sessions.value)) {
      if (!isActive(s) || !SEND_PHASES.includes(s.phase) || s.bytesTotal === null) continue;
      const cur = s.rows.find((r) => r.st === "run");
      const gone = (now.value - s.advancedAt) / 1000;
      let guess = s.speed ? s.speed * gone : 0;
      // The guess never reaches the end of the file that is on the wire, and never the total.
      const room = cur?.size ? cur.size * 0.99 : Math.max(0, s.bytesTotal - s.bytesDone) * 0.5;
      guess = Math.min(guess, room);
      const shown = Math.min(s.bytesTotal, s.bytesDone + guess);
      if (shown > s.bytesShown) s.bytesShown = shown;
      if (cur && cur.size) cur.p = Math.min(0.99, Math.max(cur.p, (s.bytesShown - s.bytesDone) / cur.size));
    }
    tick.value++;
  }

  function freeze(on: boolean) {
    frozen.value = on;
    if (on && timer) {
      window.clearInterval(timer);
      timer = 0;
    }
  }

  // ---- what the screens read ----
  /** Numbers of a session for the pod, the panel and the card. Reads `tick` and `now` so it updates. */
  function calc(s: XfSession) {
    void tick.value;
    const t = frozen.value ? (s.endedAt ?? s.startedAt + 3100) : now.value;
    const end = s.endedAt ?? t;
    const elapsed = Math.max(0, (end - s.startedAt) / 1000);
    const hasBytes = s.bytesTotal !== null && s.bytesTotal > 0;
    const cur = s.rows.find((r) => r.st === "run");
    const total = s.filesTotal ?? 0;
    let pct: number;
    if (s.phase === "done" || s.phase === "write") pct = 1;
    else if (hasBytes) pct = Math.min(1, s.bytesShown / (s.bytesTotal as number));
    else if (total > 0) pct = Math.min(1, (s.filesDone + (cur?.p ?? 0)) / total);
    else pct = 0;
    const sendingFor = s.firstBytesAt === null ? 0 : (end - s.firstBytesAt) / 1000;
    const speed = hasBytes && s.speed && sendingFor >= 1 ? s.speed : null;
    const left = speed && hasBytes ? ((s.bytesTotal as number) - s.bytesShown) / speed : null;
    return {
      pct,
      hasBytes,
      bytes: s.bytesShown,
      speed,
      left,
      elapsed,
      curN: Math.min(s.filesDone + 1, Math.max(total, 1)),
      total,
      cur,
    };
  }

  const counts = (s: XfSession) => {
    void tick.value;
    let done = 0;
    let conf = 0;
    let fail = 0;
    let rest = 0;
    for (const r of s.rows) {
      if (r.st === "done") done++;
      else if (r.st === "conf") (conf++, done++);
      else if (r.st === "fail") fail++;
      else rest++;
    }
    return { all: s.rows.length, done, conf, fail, rest, bad: conf + fail };
  };

  /** The session the status pod shows for this working copy, or null. */
  function podSession(wcPath: string | null): XfSession | null {
    void tick.value;
    for (const k of [wcPath ?? "", "checkout"]) {
      const s = get(latestBy.value[k]);
      if (!s || s.dismissed) continue;
      if (isActive(s) || s.phase === "fail" || s.phase === "cancelled" || s.phase === "stopped") return s;
    }
    return null;
  }
  /** The newest finished or running session of a working copy (for "详情" after the end). */
  function latestOf(wcPath: string | null): XfSession | null {
    return get(latestBy.value[wcPath ?? "checkout"]);
  }
  /** The session behind a command log entry: same verb, same working copy, started within seconds. */
  function forLog(subcommand: string, wc: string | null, startedMs: number): XfSession | null {
    const verb = subcommand === "checkout" ? "checkout" : subcommand;
    for (const s of Object.values(sessions.value)) {
      if (s.resultsIn !== verb || (s.op !== "checkout" && s.wcPath !== wc)) continue;
      if (Math.abs(s.startedAt - startedMs) < 15000 && (s.hasPlan || s.rows.length || s.phase !== "scan")) return s;
    }
    return null;
  }

  const panel = computed(() => get(panelId.value));

  // ---- screenshots / tests ----
  /** Put a ready-made session in place (mock scenarios). */
  function seed(s: XfSession) {
    sessions.value[s.id] = s;
    latestBy.value[keyOf(s)] = s.id;
    tick.value++;
  }
  function reset() {
    sessions.value = {};
    latestBy.value = {};
    panelId.value = null;
    for (const k of Object.keys(activeBy)) activeBy[k] = undefined;
    maps.clear();
    planRows.clear();
    tick.value++;
  }

  /** A transfer (checkout, update, commit) of this working copy is running. */
  function isRunningIn(wcPath: string): boolean {
    return Object.values(sessions.value).some((s) => s.wcPath === wcPath && isActive(s));
  }

  return {
    sessions,
    tick,
    now,
    latestBy,
    panelId,
    panel,
    frozen,
    begin,
    get,
    finish,
    fail,
    stopped,
    dismiss,
    askCancel,
    keep,
    doCancel,
    openPanel,
    closePanel,
    listen,
    stopListening,
    calc,
    counts,
    podSession,
    isRunningIn,
    latestOf,
    forLog,
    freeze,
    seed,
    reset,
    onEvent,
  };
});
