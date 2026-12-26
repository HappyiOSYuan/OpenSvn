// State and operations of the "all files" view (one entry per working copy). The backend commands are in api/svn.ts.
import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import {
  svnAdd,
  svnDelete,
  svnDeleteUnversioned,
  svnDiff,
  svnCopyInWc,
  svnFileOpUndo,
  svnSetDepth,
  svnFixRename,
  svnIgnore,
  svnLock,
  svnLockInfo,
  svnMove,
  svnMoveMany,
  svnPropDelete,
  svnPropSet,
  svnRenameCandidates,
  svnUnignore,
  svnUnlock,
  toCommandError,
  wcItemDetail,
  wcListDir,
  svnIgnorePreview,
} from "../api/svn";
import type { CommandError, DirItem, ForceItem, IgnoreChange, IgnoreMode, ItemDetail, LockInfo, MoveResult, RenameCandidate, SvnStatus } from "../api/types";
import { trashName } from "../utils/conflict";
import {
  ancestorsOf,
  COLS,
  isUnversioned,
  itemChanged,
  joinPath,
  nameOf,
  parentOf,
  sortItems,
  type ColKey,
  type SortKey,
} from "../utils/files";
import { usePodStore } from "./pod";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { listText } from "../i18n";
import { t, type LiveText } from "../i18n";

export interface DirState {
  items: DirItem[];
  phase: "loading" | "ready" | "error";
  /** Reading again while the old listing shows. */
  refreshing: boolean;
  error: string;
}

export interface LockEntry {
  phase: "loading" | "ready" | "error";
  info: LockInfo | null;
  error: string;
}

export type InspTab = "detail" | "diff" | "props";

export type FileDialog =
  | { kind: "lock"; targets: string[] }
  | { kind: "break"; path: string; info: LockInfo }
  | { kind: "ignore"; targets: string[]; mode: IgnoreMode }
  | { kind: "unignore"; path: string }
  | { kind: "move"; sources: string[]; dest?: string }
  | { kind: "delete"; targets: string[] }
  | { kind: "pair"; missing: string }
  | { kind: "exclude"; path: string }
  | { kind: "fetch"; path: string }
  | { kind: "wccopy"; path: string };

interface Prefs {
  tab: "changes" | "all";
  hidden: Partial<Record<ColKey, boolean>>;
  shown: Partial<Record<ColKey, boolean>>;
  widths: Partial<Record<ColKey, number>>;
  forceNarrow: Partial<Record<ColKey, boolean>>;
  sortKey: SortKey;
  sortDir: "asc" | "desc";
  inspOpen: boolean;
  inspH: number;
  tabPref: InspTab;
  showIgnored: boolean;
  onlyChanged: boolean;
  noPair: string[];
}

const PREF_KEY = "opensvn.files.v1";
const defaultPrefs = (): Prefs => ({
  tab: "changes",
  hidden: {},
  shown: {},
  widths: {},
  forceNarrow: {},
  sortKey: "name",
  sortDir: "asc",
  inspOpen: true,
  inspH: 256,
  tabPref: "detail",
  showIgnored: false,
  onlyChanged: false,
  noPair: [],
});
function loadPrefs(): Record<string, Prefs> {
  try {
    return JSON.parse(localStorage.getItem(PREF_KEY) ?? "{}") as Record<string, Prefs>;
  } catch {
    return {};
  }
}

export interface WcFiles {
  dirs: Record<string, DirState>;
  open: Record<string, true>;
  selected: string[];
  focus: string | null;
  anchor: string | null;
  search: string;
  crawl: { running: boolean; capped: boolean; done: boolean; scanned: number; allow: boolean };
  locks: Record<string, LockEntry>;
  pairs: RenameCandidate[];
  renaming: { path: string; value: string } | null;
  locate: string | null;
  flash: Record<string, true>;
  pairHi: string | null;
  /** A refresh of the whole view runs. */
  refreshing: boolean;
  /** Names of the properties changed on the root directory (the toolbar hint). */
  rootProps: string[];
  /** Bumps the open diff / detail. */
  stamp: number;
  /** Rows that came in with the last expand (they fade in one after another). */
  enter: string[];
  /** Where the next render should put the view: scroll to the row of this path. */
  reveal: { path: string; seq: number } | null;
}


export const useFilesStore = defineStore("files", () => {
  const pod = usePodStore();
  const prefsAll = ref<Record<string, Prefs>>(loadPrefs());
  const states = reactive<Record<string, WcFiles>>({});
  const dialog = ref<FileDialog | null>(null);
  /** Whether the toolbar offers a narrow-window layout; set by the view. */
  const narrow = ref(false);

  function savePrefs() {
    localStorage.setItem(PREF_KEY, JSON.stringify(prefsAll.value));
  }
  const prefs = (wc: string): Prefs => {
    if (!prefsAll.value[wc]) prefsAll.value[wc] = defaultPrefs();
    return prefsAll.value[wc];
  };
  function setPref<K extends keyof Prefs>(wc: string, key: K, value: Prefs[K]) {
    prefs(wc)[key] = value;
    savePrefs();
  }

  function of(wc: string): WcFiles {
    if (!states[wc]) {
      states[wc] = {
        dirs: {},
        open: {},
        selected: [],
        focus: null,
        anchor: null,
        search: "",
        crawl: { running: false, capped: false, done: false, scanned: 0, allow: false },
        locks: {},
        pairs: [],
        renaming: null,
        locate: null,
        flash: {},
        pairHi: null,
        refreshing: false,
        rootProps: [],
        stamp: 0,
        enter: [],
        reveal: null,
      };
    }
    return states[wc];
  }

  // ---- the two views of a working copy ----
  const tabOf = (wc: string) => prefs(wc).tab;
  function setTab(wc: string, tab: "changes" | "all") {
    setPref(wc, "tab", tab);
    if (tab === "all") void ensureRoot(wc);
  }

  // ---- listings ----
  const inflight = new Map<string, Promise<void>>();
  async function loadDir(wc: string, dir: string, opts: { force?: boolean } = {}): Promise<void> {
    const s = of(wc);
    const cur = s.dirs[dir];
    if (cur && cur.phase === "ready" && !opts.force) return;
    const key = `${wc}\u0000${dir}`;
    const running = inflight.get(key);
    if (running) return running;
    if (!cur) s.dirs[dir] = { items: [], phase: "loading", refreshing: false, error: "" };
    else if (cur.phase === "error") Object.assign(cur, { phase: "loading", error: "" });
    else cur.refreshing = true;
    const run = (async () => {
      try {
        const items = await wcListDir(wc, dir, prefs(wc).showIgnored);
        s.dirs[dir] = { items, phase: "ready", refreshing: false, error: "" };
      } catch (e) {
        const err = toCommandError(e);
        const had = s.dirs[dir]?.items ?? [];
        s.dirs[dir] = { items: had, phase: had.length && s.dirs[dir]?.phase === "ready" ? "ready" : "error", refreshing: false, error: err.message };
        if (!had.length) s.dirs[dir].phase = "error";
      } finally {
        inflight.delete(key);
      }
    })();
    inflight.set(key, run);
    return run;
  }
  const ensureRoot = (wc: string) => loadDir(wc, "");

  /** Read the directories again (only the ones that are loaded). */
  async function reloadDirs(wc: string, dirs: Iterable<string>) {
    const s = of(wc);
    const want = [...new Set(dirs)].filter((d) => s.dirs[d]);
    await Promise.all(want.map((d) => loadDir(wc, d, { force: true })));
  }
  /** Reload the directories holding `paths` and every loaded directory above them (their change counts moved). */
  async function reloadAround(wc: string, paths: string[]) {
    const dirs = new Set<string>();
    for (const p of paths) {
      const par = parentOf(p);
      dirs.add(par);
      for (const a of ancestorsOf(p)) dirs.add(a);
      dirs.add("");
    }
    await reloadDirs(wc, dirs);
  }

  function toggle(wc: string, dir: string, force?: boolean) {
    const s = of(wc);
    const on = force ?? !s.open[dir];
    if (on) {
      s.open[dir] = true;
      void loadDir(wc, dir);
    } else delete s.open[dir];
  }
  function collapseAll(wc: string) {
    of(wc).open = {};
  }
  /** Expand every directory above `path` (and read them). */
  async function expandTo(wc: string, path: string) {
    const s = of(wc);
    for (const a of ancestorsOf(path)) {
      s.open[a] = true;
      await loadDir(wc, a);
    }
  }
  /** Scroll the table to `path` and outline it for a moment. */
  async function locatePath(wc: string, path: string) {
    const s = of(wc);
    s.search = "";
    const p = prefs(wc);
    if (p.onlyChanged) setPref(wc, "onlyChanged", false);
    await ensureRoot(wc);
    await expandTo(wc, path);
    s.selected = [path];
    s.focus = path;
    s.anchor = path;
    s.locate = path;
    s.reveal = { path, seq: (s.reveal?.seq ?? 0) + 1 };
    window.setTimeout(() => {
      if (s.locate === path) s.locate = null;
    }, 1500);
  }
  /** From the changes view: switch to all files and find the row. */
  async function showInAll(wc: string, path: string) {
    setPref(wc, "tab", "all");
    await locatePath(wc, path);
  }

  // ---- whole-view refresh and syncing with the status snapshot ----
  async function refreshAll(wc: string) {
    const s = of(wc);
    s.refreshing = true;
    s.locks = {};
    s.stamp++;
    try {
      const keep = Object.keys(s.dirs).filter((d) => s.open[d] || d === "");
      for (const d of Object.keys(s.dirs)) if (!keep.includes(d)) delete s.dirs[d];
      s.crawl = { running: false, capped: false, done: false, scanned: 0, allow: false };
      await Promise.all([reloadDirs(wc, keep), loadPairs(wc)]);
    } finally {
      s.refreshing = false;
    }
  }

  function isChangedStatus(st: SvnStatus): boolean {
    return st.status !== "ignored" && st.status !== "external" && st.status !== "normal" ? true : st.prop_status === "modified" || st.prop_status === "conflicted";
  }
  /** Compares every loaded listing with the status list and reads again the ones that disagree. */
  function syncWith(wc: string, list: SvnStatus[]) {
    const s = of(wc);
    const changed = new Map<string, SvnStatus>();
    for (const st of list) if (isChangedStatus(st)) changed.set(st.path === "." ? "" : st.path, st);
    const stale: string[] = [];
    for (const [dir, ds] of Object.entries(s.dirs)) {
      if (ds.phase !== "ready" || ds.refreshing) continue;
      const own = dir ? findItem(wc, dir) : null;
      if (own && isUnversioned(own)) continue;
      let diff = false;
      for (const it of ds.items) {
        if (it.status === "ignored" || it.status === "external") continue;
        if (it.status === "unversioned" && changed.get(it.path)?.status !== "unversioned") {
          diff = true;
          break;
        }
        const should = changed.has(it.path);
        if (should !== itemChanged(it) && !(it.kind === "dir" && !should && it.status === "unversioned")) {
          diff = true;
          break;
        }
      }
      if (!diff) {
        // A changed path directly in this directory that the listing does not have.
        for (const p of changed.keys()) {
          if (p && parentOf(p) === dir && !ds.items.some((it) => it.path === p)) {
            diff = true;
            break;
          }
        }
      }
      if (diff) stale.push(dir);
    }
    if (stale.length) void reloadDirs(wc, stale.slice(0, 12));
    // The root's own property change (the toolbar hint)
    const root = list.find((x) => x.path === "." || x.path === "");
    if (root && root.prop_status === "modified") void loadRootProps(wc);
    else s.rootProps = [];
  }
  async function loadRootProps(wc: string) {
    try {
      const d = await svnDiff(wc, ".");
      of(wc).rootProps = d.props.map((p) => p.name);
    } catch {
      of(wc).rootProps = [];
    }
  }

  function findItem(wc: string, path: string): DirItem | null {
    const dir = of(wc).dirs[parentOf(path)];
    return dir?.items.find((i) => i.path === path) ?? null;
  }

  // ---- sorting, columns, toggles ----
  function setSort(wc: string, key: SortKey) {
    const p = prefs(wc);
    if (p.sortKey === key) p.sortDir = p.sortDir === "asc" ? "desc" : "asc";
    else {
      p.sortKey = key;
      const col = COLS.find((c) => c.key === key);
      p.sortDir = col?.desc ? "desc" : "asc";
    }
    savePrefs();
  }
  function setColShown(wc: string, key: ColKey, on: boolean, narrowWindow: boolean) {
    const def = COLS.find((c) => c.key === key);
    if (!def) return;
    const p = prefs(wc);
    if (def.narrow && narrowWindow) {
      p.forceNarrow[key] = on;
      if (on) delete p.hidden[key];
    }
    if (def.optional) p.shown[key] = on;
    else p.hidden[key] = !on;
    if (on && def.narrow) delete p.hidden[key];
    savePrefs();
  }
  function setWidth(wc: string, key: ColKey, w: number) {
    prefs(wc).widths[key] = Math.round(w);
    savePrefs();
  }
  function resetCols(wc: string) {
    const p = prefs(wc);
    p.hidden = {};
    p.shown = {};
    p.widths = {};
    p.forceNarrow = {};
    savePrefs();
  }
  function setShowIgnored(wc: string, on: boolean) {
    setPref(wc, "showIgnored", on);
    const s = of(wc);
    s.crawl = { running: false, capped: false, done: false, scanned: 0, allow: false };
    void reloadDirs(wc, Object.keys(s.dirs));
  }

  // ---- selection ----
  function select(wc: string, paths: string[], focus?: string | null) {
    const s = of(wc);
    s.selected = paths;
    s.focus = focus === undefined ? (paths[paths.length - 1] ?? null) : focus;
    if (s.selected.length <= 1) s.anchor = s.focus;
  }

  // ---- searching the whole working copy ----
  const CAP = 20000;
  async function crawlAll(wc: string) {
    const s = of(wc);
    if (s.crawl.running || s.crawl.done) return;
    s.crawl.running = true;
    s.crawl.capped = false;
    const queue: string[] = [""];
    const seen = new Set<string>();
    let scanned = 0;
    const worker = async () => {
      for (;;) {
        if (!s.crawl.running) return;
        if (scanned >= CAP && !s.crawl.allow) {
          s.crawl.capped = true;
          return;
        }
        const dir = queue.shift();
        if (dir === undefined) {
          if (pending === 0) return;
          await new Promise((r) => window.setTimeout(r, 20));
          continue;
        }
        if (seen.has(dir)) continue;
        seen.add(dir);
        pending++;
        try {
          await loadDir(wc, dir);
          const items = s.dirs[dir]?.items ?? [];
          scanned += items.length;
          s.crawl.scanned = scanned;
          for (const it of items) {
            if (it.kind === "dir" && !["unversioned", "ignored", "external", "missing", "deleted"].includes(it.status)) queue.push(it.path);
          }
        } finally {
          pending--;
        }
      }
    };
    let pending = 0;
    await Promise.all([worker(), worker(), worker(), worker()]);
    if (!s.crawl.capped && s.crawl.running) s.crawl.done = true;
    s.crawl.running = false;
  }
  function continueCrawl(wc: string) {
    const s = of(wc);
    s.crawl.allow = true;
    s.crawl.capped = false;
    void crawlAll(wc);
  }

  // ---- rename pairs (a file renamed in the Finder) ----
  async function loadPairs(wc: string) {
    try {
      const list = await svnRenameCandidates(wc);
      of(wc).pairs = list;
    } catch {
      of(wc).pairs = [];
    }
  }
  const pairKey = (c: RenameCandidate) => `${c.missing}\u0000${c.untracked}`;
  /** The pairs that are certain (same content) and not dismissed. */
  function livePairs(wc: string): RenameCandidate[] {
    const dismissed = new Set(prefs(wc).noPair);
    return of(wc).pairs.filter((c) => c.confidence === "same_content" && !dismissed.has(pairKey(c)));
  }
  function pairOf(wc: string, path: string): RenameCandidate | null {
    return livePairs(wc).find((c) => c.missing === path || c.untracked === path) ?? null;
  }
  function dismissPair(wc: string, c: RenameCandidate) {
    const p = prefs(wc);
    if (!p.noPair.includes(pairKey(c))) p.noPair = [...p.noPair, pairKey(c)];
    savePrefs();
    pod.result({ wcPath: wc, tone: "info", title: () => t("好的，不再把这两个文件当作改名"), sub: () => t("仍可在缺失文件的右键菜单里手动配对") });
  }

  // ---- locks ----
  const needsAutoLock = (i: DirItem) => i.kind === "file" && (i.needs_lock || i.locked);
  async function queryLock(wc: string, target: string, force = false) {
    const s = of(wc);
    const cur = s.locks[target];
    if (cur && !force && (cur.phase === "loading" || cur.phase === "ready")) return;
    s.locks[target] = { phase: "loading", info: null, error: "" };
    try {
      const info = await runWithAuth((c) => svnLockInfo(wc, target, c));
      s.locks[target] = { phase: "ready", info, error: "" };
    } catch (e) {
      s.locks[target] = { phase: "error", info: null, error: toCommandError(e).message };
    }
  }
  function lockMessage(err: CommandError): string {
    if (err.kind === "locked_by_other") return t("加锁失败：{owner} 已经锁定了这个文件", { owner: err.owner ?? t("别人") });
    if (err.kind === "lock_lost") return t("你的锁已经失效，服务器上没有这把锁了");
    if (err.kind === "hook_rejected") return err.hook_name ? t("服务器的 {hook} 钩子拒绝了这次操作", { hook: err.hook_name }) : t("服务器的钩子拒绝了这次操作");
    return err.message;
  }
  async function doLock(wc: string, targets: string[], comment: string, force = false): Promise<boolean> {
    const id = `files-lock:${wc}`;
    const name = () => (targets.length === 1 ? nameOf(targets[0]) : t("{n} 个文件", { n: targets.length }));
    pod.task({ id, wcPath: wc, title: force ? () => t("正在抢锁") : () => t("正在加锁"), sub: name });
    try {
      const r = await runWithAuth((c) => svnLock(wc, [...targets], comment, force, c));
      pod.clear(id);
      for (const item of r.done) delete of(wc).locks[item];
      if (r.failed.length) {
        const f = r.failed[0];
        pod.result({ wcPath: wc, tone: "warn", title: () => t("{n} 个已加锁，{n2} 个没成功", { n: r.done.length, n2: r.failed.length }), sub: () => lockMessage(f.error), persistent: true });
      } else {
        const readonlyNote = targets.some((item) => findItem(wc, item)?.needs_lock);
        pod.result({ wcPath: wc, title: () => t("已加锁 {name}", { name: name() }), sub: readonlyNote ? () => t("文件已变为可写，提交时会自动解锁") : () => t("提交时会自动解锁") });
      }
      await afterOp(wc, targets);
      for (const item of r.done) void queryLock(wc, item, true);
      return true;
    } catch (e) {
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "cancelled" || err.kind === "auth_required") return false;
      pod.result({ wcPath: wc, tone: "err", title: () => lockMessage(err), sub: err.kind === "locked_by_other" ? () => t("你的本地文件没有变化") : undefined, persistent: true });
      for (const item of targets) void queryLock(wc, item, true);
      return false;
    }
  }
  async function doUnlock(wc: string, targets: string[], force = false): Promise<boolean> {
    const id = `files-unlock:${wc}`;
    const name = () => (targets.length === 1 ? nameOf(targets[0]) : t("{n} 个文件", { n: targets.length }));
    pod.task({ id, wcPath: wc, title: force ? () => t("正在强制解锁") : () => t("正在解锁"), sub: name });
    try {
      const r = await runWithAuth((c) => svnUnlock(wc, [...targets], force, c));
      pod.clear(id);
      for (const item of targets) delete of(wc).locks[item];
      if (r.failed.length && !r.done.length) throw r.failed[0].error;
      const ro = targets.some((item) => findItem(wc, item)?.needs_lock);
      pod.result({
        wcPath: wc,
        tone: r.failed.length ? "warn" : "ok",
        title: force ? () => t("已强制解锁 {name}", { name: name() }) : () => t("已解锁 {name}", { name: name() }),
        sub: ro ? () => t("文件回到只读，别人现在可以加锁") : () => t("别人现在可以加锁和提交它"),
        persistent: r.failed.length > 0,
      });
      await afterOp(wc, targets);
      for (const item of targets) void queryLock(wc, item, true);
      return true;
    } catch (e) {
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "cancelled") return false;
      if (err.kind === "lock_lost") {
        pod.result({ wcPath: wc, tone: "warn", title: () => t("你的锁已经失效"), sub: () => t("服务器上没有这把锁了，本地记录已清掉"), persistent: true });
        await afterOp(wc, targets);
        for (const item of targets) void queryLock(wc, item, true);
        return true;
      }
      pod.result({
        wcPath: wc,
        tone: "err",
        title: err.kind === "hook_rejected" ? (err.hook_name ? () => t("服务器的 {hook} 钩子拒绝了强制解锁", { hook: err.hook_name ?? "" }) : () => t("服务器的钩子拒绝了强制解锁")) : () => t("解锁失败"),
        sub: (err.kind === "hook_rejected" ? err.hook_output : null) ?? err.message,
        persistent: true,
      });
      return false;
    }
  }

  // ---- after an operation ----
  async function afterOp(wc: string, paths: string[]) {
    const wcs = useWcStore();
    await Promise.all([reloadAround(wc, paths), wcs.refresh(wc, { quiet: true })]);
    void loadPairs(wc);
    of(wc).stamp++;
  }
  function flashRows(wc: string, paths: string[]) {
    const s = of(wc);
    for (const p of paths) s.flash[p] = true;
    window.setTimeout(() => {
      for (const p of paths) delete s.flash[p];
    }, 3000);
  }

  /** The undo form of the status pod for a move / delete snapshot. */
  function offerFileUndo(wc: string, snapshotId: string | null, o: { title: LiveText; sub?: LiveText; undone: LiveText; paths: string[]; viewSnapshot?: boolean }) {
    if (!snapshotId) {
      pod.result({ wcPath: wc, title: o.title, sub: o.sub });
      return;
    }
    pod.undo({
      wcPath: wc,
      title: o.title,
      sub: o.sub,
      onUndo: () => {
        void (async () => {
          try {
            const r = await svnFileOpUndo(wc, snapshotId);
            if (r.failed.length) {
              pod.result({ wcPath: wc, tone: "warn", title: () => t("{restored} 项已恢复，{n} 项没成功", { restored: r.restored, n: r.failed.length }), sub: r.failed[0].message, persistent: true });
            } else pod.result({ wcPath: wc, title: o.undone });
          } catch (e) {
            pod.result({ wcPath: wc, tone: "err", title: () => t("撤销失败"), sub: toCommandError(e).message, persistent: true });
          }
          await afterOp(wc, o.paths);
        })();
      },
      onView: o.viewSnapshot ? () => void useTmStore().openDrawer({ snapId: snapshotId }) : undefined,
    });
  }

  // ---- exclude / get back / copy (2.3.0) ----
  /** Take a directory out of the working copy (it is deleted locally, the server keeps it): `svn update --set-depth exclude`. */
  async function doExclude(wc: string, path: string): Promise<boolean> {
    const id = `files-depth:${wc}`;
    const name = nameOf(path);
    pod.task({ id, wcPath: wc, title: () => t("正在排除 {name}", { name }), sub: "svn update --set-depth exclude" });
    try {
      await runWithAuth((c) => svnSetDepth(wc, path, "exclude", c));
      pod.clear(id);
      await afterOp(wc, [path]);
      pod.result({
        wcPath: wc,
        title: () => t("已从工作副本中排除 {name}", { name }),
        sub: () => t("本地删掉了，服务器上不变"),
        buttons: [{ label: () => t("取回"), kind: "secondary", run: () => openDialog({ kind: "fetch", path }) }],
        ttl: 6000,
      });
      return true;
    } catch (e) {
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "cancelled") return false;
      if (err.kind === "has_local_changes") {
        const n = err.items?.length ?? 0;
        pod.result({ wcPath: wc, tone: "warn", title: () => t("没能排除 {name}：里面有 {n} 处本地改动", { name, n: n || "" }), sub: () => t("先提交或还原这些改动，再排除"), persistent: true });
      } else pod.result({ wcPath: wc, tone: "err", title: () => t("没能排除 {name}", { name }), sub: err.message, persistent: true });
      return false;
    }
  }
  /** Get an excluded (or shallow) directory back at a depth: `svn update --set-depth infinity|files|immediates`. */
  async function doFetch(wc: string, path: string, depth: "infinity" | "files" | "immediates"): Promise<boolean> {
    const id = `files-depth:${wc}`;
    const name = nameOf(path);
    pod.task({ id, wcPath: wc, title: () => t("正在取回 {name}", { name }), sub: `svn update --set-depth ${depth}` });
    try {
      await runWithAuth((c) => svnSetDepth(wc, path, depth, c));
      pod.clear(id);
      await afterOp(wc, [path]);
      pod.result({ wcPath: wc, title: () => t("已取回 {name}", { name }), ttl: 4000 });
      return true;
    } catch (e) {
      pod.clear(id);
      const err = toCommandError(e);
      if (err.kind === "cancelled") return false;
      pod.result({ wcPath: wc, tone: "err", title: () => t("没能取回 {name}", { name }), sub: err.message, persistent: true });
      return false;
    }
  }
  /** `svn copy` inside the working copy: nothing is on the server until the commit. A taken name gets " 2". */
  async function copyInWc(wc: string, from: string, to: string): Promise<boolean> {
    try {
      const r = await svnCopyInWc(wc, from, to);
      const finalName = nameOf(r.to);
      offerFileUndo(wc, r.snapshot_id, {
        title: () => t("已复制为 {finalName}", { finalName }),
        sub: r.renamed ? () => t("带着历史（svn copy），名字重了，加了序号") : () => t("带着历史（svn copy）"),
        undone: () => t("已撤销复制，复制出来的文件已删除"),
        paths: [from, r.to],
      });
      await afterOp(wc, [from, r.to]);
      const s = of(wc);
      s.selected = [r.to];
      s.focus = r.to;
      s.anchor = r.to;
      flashRows(wc, [r.to]);
      return true;
    } catch (e) {
      const err = toCommandError(e);
      pod.result({ wcPath: wc, tone: "err", title: err.kind === "target_exists" ? () => t("没能复制：这个名字已经有了") : () => t("没能复制 {name}", { name: nameOf(from) }), sub: err.message, persistent: true });
      return false;
    }
  }

  // ---- rename / move / delete ----
  function startRename(wc: string, path: string) {
    const s = of(wc);
    s.renaming = { path, value: nameOf(path) };
  }
  function cancelRename(wc: string) {
    of(wc).renaming = null;
  }
  async function commitRename(wc: string, path: string, newName: string): Promise<boolean> {
    const s = of(wc);
    const to = joinPath(parentOf(path), newName);
    s.renaming = null;
    if (to === path) return true;
    const from = nameOf(path);
    try {
      const r = await svnMove(wc, path, to);
      offerFileUndo(wc, r.snapshot_id, { title: () => t("已改名为 {newName}", { newName }), sub: () => t("svn move，历史保留"), undone: () => t("已撤销改名"), paths: [path, to] });
      await afterOp(wc, [path, to]);
      s.selected = [to];
      s.focus = to;
      s.anchor = to;
      flashRows(wc, [to]);
      return true;
    } catch (e) {
      const err = toCommandError(e);
      pod.result({ wcPath: wc, tone: "err", title: err.kind === "target_exists" ? () => t("没能改名：{newName} 已经存在", { newName }) : () => t("没能把 {from} 改名", { from }), sub: err.message, persistent: true });
      return false;
    }
  }
  async function moveInto(wc: string, sources: string[], destDir: string): Promise<boolean> {
    const s = of(wc);
    try {
      const r: MoveResult = await svnMoveMany(wc, [...sources], destDir === "" ? "." : destDir);
      const label = destDir === "" ? t("根目录") : nameOf(destDir);
      offerFileUndo(wc, r.snapshot_id, { title: () => t("已移动 {n} 项到 {label}", { n: sources.length, label }), sub: () => t("svn move，历史保留"), undone: () => t("已撤销移动"), paths: [...sources, ...r.moved.map((m) => m.to), destDir] });
      await afterOp(wc, [...sources, ...r.moved.map((m) => m.to), joinPath(destDir, "x")]);
      s.open[destDir] = true;
      await loadDir(wc, destDir);
      const moved = r.moved.map((m) => m.to);
      s.selected = moved;
      s.focus = moved[moved.length - 1] ?? null;
      flashRows(wc, moved);
      return true;
    } catch (e) {
      const err = toCommandError(e);
      pod.result({ wcPath: wc, tone: "err", title: err.kind === "target_exists" ? () => t("没能移动：目标目录里已经有同名的项") : () => t("移动失败"), sub: err.message, persistent: true });
      return false;
    }
  }

  /** What a delete of `targets` would throw away, from the status list (local changes and untracked files below them). */
  function deleteImpact(list: SvnStatus[], targets: string[]): ForceItem[] {
    const out: ForceItem[] = [];
    for (const st of list) {
      if (!targets.some((item) => st.path === item || st.path.startsWith(`${item}/`))) continue;
      if (st.status === "unversioned") out.push({ path: st.path, status: "unversioned" });
      else if (["modified", "added", "replaced", "conflicted"].includes(st.status)) out.push({ path: st.path, status: st.status });
      else if (st.prop_status === "modified") out.push({ path: st.path, status: "props" });
    }
    return out;
  }
  /** svn delete (and the trash for untracked items). Resolves to the items needing a second look when svn refuses without force. */
  async function deleteItems(wc: string, versioned: string[], untracked: string[], force: boolean): Promise<{ ok: boolean; need?: ForceItem[] }> {
    try {
      let snapshotId: string | null = null;
      let unsaved = 0;
      if (versioned.length) {
        const r = await svnDelete(wc, [...versioned], false, force);
        snapshotId = r.snapshot_id;
      }
      let trashSnap: string | null = null;
      if (untracked.length) {
        const r = await svnDeleteUnversioned(wc, [...untracked]);
        trashSnap = r.snapshot_id;
      }
      const all = [...versioned, ...untracked];
      const name = () => (all.length === 1 ? nameOf(all[0]) : t("{n} 项", { n: all.length }));
      const tm = useTmStore();
      if (versioned.length) {
        if (trashSnap) unsaved = await tm.unsavedOf(wc, trashSnap);
        offerFileUndo(wc, snapshotId, {
          title: () => t("已删除 {name}", { name: name() }),
          sub: () => t("svn delete，提交后从仓库删除"),
          undone: () => t("已恢复 {n} 项", { n: all.length }),
          paths: all,
          viewSnapshot: true,
        });
      } else {
        const title = () => t("已将 {name} 移到{name2}", { name: name(), name2: trashName() });
        if (!tm.offerUndo(wc, trashSnap, title, undefined)) pod.result({ wcPath: wc, title });
      }
      void unsaved;
      of(wc).selected = [];
      of(wc).focus = null;
      await afterOp(wc, all);
      return { ok: true };
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind === "needs_force") return { ok: false, need: err.items ?? [] };
      pod.result({ wcPath: wc, tone: "err", title: () => t("删除失败"), sub: err.message, persistent: true });
      return { ok: false };
    }
  }

  async function fixRename(wc: string, missing: string, untracked: string): Promise<boolean> {
    try {
      const r = await svnFixRename(wc, missing, untracked);
      offerFileUndo(wc, r.snapshot_id, {
        title: () => t("已按改名修复"),
        sub: () => t("{name} → {name2}，历史保留", { name: nameOf(missing), name2: nameOf(untracked) }),
        undone: () => t("已撤销，回到缺失 + 未跟踪"),
        paths: [missing, untracked],
      });
      await afterOp(wc, [missing, untracked]);
      flashRows(wc, [untracked]);
      return true;
    } catch (e) {
      pod.result({ wcPath: wc, tone: "err", title: () => t("没能按改名修复"), sub: toCommandError(e).message, persistent: true });
      return false;
    }
  }

  // ---- ignore ----
  async function ignorePreview(wc: string, targets: string[], mode: IgnoreMode): Promise<IgnoreChange[]> {
    return svnIgnorePreview(wc, [...targets], mode);
  }
  async function doIgnore(wc: string, targets: string[], mode: IgnoreMode): Promise<boolean> {
    try {
      const r = await svnIgnore(wc, [...targets], mode);
      const dirs = r.changes.map((c) => c.dir);
      const added = r.changes.flatMap((c) => c.added);
      const label = targets.length === 1 && mode === "file" ? nameOf(targets[0]) : mode === "pattern" ? listText(added) : t("{n} 项", { n: targets.length });
      const parent = dirs.length === 1 ? (dirs[0] === "." ? t("根目录") : nameOf(dirs[0])) : t("上级目录");
      pod.undo({
        wcPath: wc,
        title: () => t("已忽略 {label}", { label }),
        sub: () => t("{parent}的 svn:ignore 已修改，提交后对别人生效", { parent }),
        onUndo: () => {
          void (async () => {
            try {
              for (const c of r.changes) {
                const d = c.dir === "." ? "." : c.dir;
                if (c.before.trim() === "") await svnPropDelete(wc, d, "svn:ignore");
                else await svnPropSet(wc, d, "svn:ignore", c.before);
              }
              pod.result({ wcPath: wc, title: () => t("已撤销，{label} 回到未跟踪", { label }) });
            } catch (e) {
              pod.result({ wcPath: wc, tone: "err", title: () => t("撤销失败"), sub: toCommandError(e).message, persistent: true });
            }
            await afterOp(wc, targets);
          })();
        },
      });
      await afterOp(wc, targets);
      return true;
    } catch (e) {
      pod.result({ wcPath: wc, tone: "err", title: () => t("忽略失败"), sub: toCommandError(e).message, persistent: true });
      return false;
    }
  }
  async function doUnignore(wc: string, target: string): Promise<{ ok: boolean; patterns?: string[] }> {
    try {
      const r = await svnUnignore(wc, target);
      const parent = r.changes[0]?.dir ?? ".";
      pod.result({ wcPath: wc, title: () => t("{name} 不再忽略", { name: nameOf(target) }), sub: parent === "." ? t("现在是未跟踪，根目录的 svn:ignore 已修改") : t("现在是未跟踪，{name}的 svn:ignore 已修改", { name: nameOf(parent) }) });
      await afterOp(wc, [target]);
      return { ok: true };
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind === "pattern_match") return { ok: false, patterns: err.patterns ?? [] };
      pod.result({ wcPath: wc, tone: "err", title: () => t("没能取消忽略"), sub: err.message, persistent: true });
      return { ok: false };
    }
  }
  async function addOne(wc: string, path: string) {
    try {
      await svnAdd(wc, [path]);
      pod.result({ wcPath: wc, title: () => t("已加入 {name}", { name: nameOf(path) }), sub: () => t("提交时会一起上传") });
      await afterOp(wc, [path]);
    } catch (e) {
      pod.result({ wcPath: wc, tone: "err", title: () => t("加入失败"), sub: toCommandError(e).message, persistent: true });
    }
  }

  // ---- properties ----
  const detailCache = new Map<string, ItemDetail>();
  async function readDetail(wc: string, path: string): Promise<ItemDetail> {
    const d = await wcItemDetail(wc, path === "" ? "." : path);
    detailCache.set(`${wc}\u0000${path}`, d);
    return d;
  }
  async function setProp(wc: string, path: string, name: string, value: string): Promise<CommandError | null> {
    try {
      await svnPropSet(wc, path === "" ? "." : path, name, value);
      pod.result({ wcPath: wc, title: () => t("已设置 {name}", { name }), sub: () => t("{name} 有了属性改动，提交后生效", { name: nameOf(path) || t("根目录") }) });
      await afterOp(wc, [path]);
      return null;
    } catch (e) {
      return toCommandError(e);
    }
  }
  async function deleteProp(wc: string, path: string, name: string, old: string): Promise<boolean> {
    try {
      await svnPropDelete(wc, path === "" ? "." : path, name);
      pod.undo({
        wcPath: wc,
        title: () => t("已删除属性 {name}", { name }),
        sub: () => t("svn propdel，提交后生效"),
        onUndo: () => {
          void (async () => {
            try {
              await svnPropSet(wc, path === "" ? "." : path, name, old);
              pod.result({ wcPath: wc, title: () => t("已恢复属性 {name}", { name }) });
            } catch (e) {
              pod.result({ wcPath: wc, tone: "err", title: () => t("撤销失败"), sub: toCommandError(e).message, persistent: true });
            }
            await afterOp(wc, [path]);
          })();
        },
      });
      await afterOp(wc, [path]);
      return true;
    } catch (e) {
      pod.result({ wcPath: wc, tone: "err", title: () => t("删除属性失败"), sub: toCommandError(e).message, persistent: true });
      return false;
    }
  }

  function openDialog(d: FileDialog) {
    dialog.value = d;
  }
  const closeDialog = () => (dialog.value = null);

  const sortedItems = (wc: string, dir: string): DirItem[] => {
    const p = prefs(wc);
    return sortItems(of(wc).dirs[dir]?.items ?? [], p.sortKey, p.sortDir);
  };

  return {
    prefsAll,
    states,
    dialog,
    narrow,
    prefs,
    setPref,
    of,
    tabOf,
    setTab,
    loadDir,
    ensureRoot,
    reloadDirs,
    reloadAround,
    toggle,
    collapseAll,
    expandTo,
    locatePath,
    showInAll,
    refreshAll,
    syncWith,
    findItem,
    setSort,
    setColShown,
    setWidth,
    resetCols,
    setShowIgnored,
    select,
    crawlAll,
    continueCrawl,
    loadPairs,
    livePairs,
    pairOf,
    dismissPair,
    needsAutoLock,
    queryLock,
    lockMessage,
    doLock,
    doUnlock,
    afterOp,
    flashRows,
    startRename,
    cancelRename,
    commitRename,
    moveInto,
    doExclude,
    doFetch,
    copyInWc,
    deleteImpact,
    deleteItems,
    fixRename,
    ignorePreview,
    doIgnore,
    doUnignore,
    addOne,
    readDetail,
    setProp,
    deleteProp,
    openDialog,
    closeDialog,
    sortedItems,
  };
});
