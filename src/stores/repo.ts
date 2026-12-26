// State and operations of the repository browser: bookmarks, one level read at a time, the item shown in the inspector,
// changes made on the server (one commit each), and the dialogs that belong to it. The backend commands are in api/svn.ts.
import { postCommitPod } from "../utils/postCommit";
import { defineStore } from "pinia";
import { computed, nextTick, reactive, ref, shallowRef, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { revealInFolder } from "../api/bridge";
import {
  onSvnProgress,
  repoBlame,
  repoBookmarkAdd,
  repoBookmarkHide,
  repoBookmarkRemove,
  repoBookmarkRename,
  repoBookmarkSetUrl,
  repoBookmarksList,
  repoBookmarkUnhide,
  repoCat,
  repoCopy,
  repoDelete,
  repoInfo,
  repoListAt,
  repoLock,
  repoLog,
  repoMkdir,
  repoMove,
  repoProps,
  repoUnlock,
  svnAuthList,
  svnCancel,
  svnExport,
  svnImport,
  svnImportPreview,
  toCommandError,
} from "../api/svn";
import type { HookFault, BlameLine, CommandError, Credentials, ImportPreview, RepoBookmark, RepoCat, RepoEditResult, RepoEntry, RepoInfo, RepoProp, SvnLogEntry } from "../api/types";
import { copyText } from "../utils/clipboard";
import { checkName, nameOf, parentOf, joinPath } from "../utils/files";
import { copyMessage, firstLine, groupKeyOf, groupLabelOf, isRejection, isStale, sortEntries, urlOf } from "../utils/repo";
import { useOpenFileStore } from "./openFile";
import { usePodStore, type PodButtonInput } from "./pod";
import { useSettingsStore } from "./settings";
import { useUiStore } from "./ui";
import { useWorkspaceStore } from "./workspace";
import { t, monthDay, readText, type LiveText } from "../i18n";
import { listText } from "../i18n";

const FOLD_KEY = "opensvn.repoFold";
const LAST_KEY = "opensvn.repoLast";
export const PREVIEW_MAX = 1024 * 1024;
const IMAGE_MAX = 8 * 1024 * 1024;

export interface Dir {
  phase: "loading" | "ready" | "error";
  items: RepoEntry[];
  error: CommandError | null;
  /** Reading takes longer than 150 ms: the skeleton rows come in. */
  slow: boolean;
  /** Reading again while the old items stay (refresh, after a change). */
  refreshing: boolean;
  /** At a past revision: names that are in this directory then but not any more. */
  gone: Set<string>;
}

export type Row =
  | { t: "item"; key: string; path: string; depth: number; e: RepoEntry; open: boolean; gone: boolean }
  | { t: "sk"; key: string; depth: number; w: number }
  | { t: "empty"; key: string; depth: number }
  | { t: "edit"; key: string; depth: number; kind: "mkdir" | "rename"; path: string; e: RepoEntry | null };

export interface EditRow {
  kind: "mkdir" | "rename";
  /** The directory a new directory goes into / the directory of the renamed item. */
  parent: string;
  /** rename: the path of the item. */
  path: string;
  val: string;
  err: string;
  busy: boolean;
}
export interface CommitPop {
  kind: "mkdir" | "rename";
  /** What it does, for the first line (paths are shown as mono). */
  what: string;
  detail: string;
  msg: string;
  busy: boolean;
  err: string;
}
export interface Detail {
  log: SvnLogEntry[] | null;
  logPhase: "idle" | "loading" | "ready" | "error";
  logMore: boolean;
  logLimit: number;
  props: RepoProp[] | null;
  propsPhase: "idle" | "loading" | "ready" | "error";
  cat: RepoCat | null;
  catPhase: "idle" | "loading" | "ready" | "error";
  catErr: string;
  blame: BlameLine[] | null;
  blamePhase: "idle" | "loading" | "ready" | "error";
  blameErr: string;
  info: RepoInfo | null;
}
export interface Rejection {
  kind: "authz" | "hook";
  message: string;
  hook: string;
  /** The hook svn named; null when it did not. */
  hookName: string | null;
  /** The hook script itself is broken. */
  fault: HookFault | null;
  what: string;
  msg: string;
  target: string;
  user: string;
  retry: (() => void) | null;
}

export type Dlg =
  | { kind: "bm-add"; url?: string }
  | { kind: "bm-url"; id: string }
  | { kind: "bm-del"; id: string }
  | { kind: "delete"; paths: string[] }
  | { kind: "move"; paths: string[]; dest: string | null; copy: boolean }
  | { kind: "copy"; path: string; as: "copy" | "branch" | "tag" }
  | { kind: "import"; dest: string; local: string | null }
  | { kind: "export"; url: string; file: boolean; name: string; rev: number | null; fromHistory: string | null }
  | { kind: "lock"; path: string }
  | { kind: "break"; path: string; owner: string; comment: string }
  | { kind: "reject" };

interface AfterOpts {
  select?: string | null;
  reload?: string[];
  goto?: string;
}
const rel = (p: string) => p.replace(/^(trunk|branches\/[^/]+|tags\/[^/]+)\/?/, "");
const FRESH_MS = 700;

function emptyDetail(): Detail {
  return { log: null, logPhase: "idle", logMore: false, logLimit: 20, props: null, propsPhase: "idle", cat: null, catPhase: "idle", catErr: "", blame: null, blamePhase: "idle", blameErr: "", info: null };
}

export const useRepoStore = defineStore("repo", () => {
  const pod = usePodStore();
  const ws = useWorkspaceStore();
  const settings = useSettingsStore();
  const ui = useUiStore();

  // ---- bookmarks ----
  const bookmarks = ref<RepoBookmark[]>([]);
  const loaded = ref(false);
  const folded = ref<Record<string, boolean>>(JSON.parse(localStorage.getItem(FOLD_KEY) ?? "{}"));
  const currentId = ref<string | null>(null);
  const renaming = ref<string | null>(null);
  const freshBm = ref<string | null>(null);

  const current = computed(() => bookmarks.value.find((b) => b.id === currentId.value) ?? null);
  const shown = computed(() => bookmarks.value.filter((b) => !b.hidden));
  const hiddenCount = computed(() => bookmarks.value.filter((b) => b.hidden).length);
  const groups = computed(() => {
    const out: { key: string; label: string; title: string; list: RepoBookmark[] }[] = [];
    for (const b of shown.value) {
      const key = groupKeyOf(b.url);
      let g = out.find((x) => x.key === key);
      if (!g) out.push((g = { key, label: groupLabelOf(b.url), title: b.url.replace(/^([a-z+]+:\/\/[^/]+).*/i, "$1"), list: [] }));
      g.list.push(b);
    }
    return out;
  });
  const bmKey = (b: RepoBookmark) => (b.workspaces.length && settings.hues[b.workspaces[0].path] ? b.workspaces[0].path : `repo:${b.id}`);
  const bmHue = (b: RepoBookmark) => settings.hueOf(bmKey(b));
  const hue = computed(() => (current.value ? bmHue(current.value) : { h: 258, sc: 1 }));
  const nameOfBm = (b: RepoBookmark) => b.name || b.id.split("/").filter(Boolean).pop() || b.id;

  function setFold(key: string, on: boolean) {
    folded.value = { ...folded.value, [key]: on };
    localStorage.setItem(FOLD_KEY, JSON.stringify(folded.value));
  }
  /** 每个书签都有自己的色相（有工作副本的沿用工作副本的）。 */
  function ensureBmHues() {
    for (const b of bookmarks.value) settings.ensureHueFor(bmKey(b));
  }
  watch(() => bookmarks.value.map((b) => b.id).join(), ensureBmHues);
  async function loadBookmarks() {
    try {
      const list = await repoBookmarksList();
      bookmarks.value = list;
      ensureBmHues();
    } catch {
      /* no bookmarks until the backend answers */
    }
    loaded.value = true;
    if (currentId.value && !bookmarks.value.some((b) => b.id === currentId.value)) currentId.value = null;
  }

  async function renameBookmark(id: string, name: string) {
    const n = name.trim();
    renaming.value = null;
    if (!n || n === bookmarks.value.find((b) => b.id === id)?.name) return;
    try {
      await repoBookmarkRename(id, n);
      await loadBookmarks();
    } catch (e) {
      pod.result({ wcPath: null, tone: "err", title: () => t("没能改名"), sub: firstLine(toCommandError(e).message) });
    }
  }
  /** Change only the bookmark's address (verified first). Its colour and, if open, the view follow it. */
  async function setBookmarkUrl(id: string, url: string) {
    const before = bookmarks.value.find((b) => b.id === id);
    const hue = before ? bmHue(before) : null;
    const after = await runWithAuth((c) => repoBookmarkSetUrl(id, url, c));
    await loadBookmarks();
    const now = bookmarks.value.find((b) => b.id === after.id) ?? after;
    if (hue && !now.workspaces.length) settings.setHue(bmKey(now), hue);
    if (currentId.value === id || currentId.value === null) await openBookmark(now.id);
    pod.result({ wcPath: null, title: () => t("已修改书签 {name} 的地址", { name: nameOfBm(now) }), sub: now.url, ttl: 4000 });
  }
  async function removeBookmark(id: string) {
    try {
      await repoBookmarkRemove(id);
      if (currentId.value === id) currentId.value = null;
      await loadBookmarks();
      pod.result({ wcPath: null, title: () => t("已删除书签"), sub: () => t("服务器上不变"), ttl: 4000 });
    } catch (e) {
      pod.result({ wcPath: null, tone: "err", title: () => t("没能删除书签"), sub: firstLine(toCommandError(e).message) });
    }
  }
  async function hideBookmark(id: string) {
    const b = bookmarks.value.find((x) => x.id === id);
    try {
      await repoBookmarkHide(id);
      await loadBookmarks();
      pod.undo({
        wcPath: null,
        title: b ? () => t("已隐藏 {name}", { name: nameOfBm(b) }) : () => t("已隐藏书签"),
        sub: b?.workspaces.length ? () => t("删掉工作副本「{name}」前不会再出现", { name: b.workspaces[0].name }) : undefined,
        seconds: 5,
        onUndo: () => void unhideBookmark(id),
      });
    } catch (e) {
      pod.result({ wcPath: null, tone: "err", title: () => t("没能隐藏书签"), sub: firstLine(toCommandError(e).message) });
    }
  }
  async function unhideBookmark(id: string) {
    try {
      await repoBookmarkUnhide(id);
      await loadBookmarks();
    } catch {
      /* the list reloads on the next change */
    }
  }
  async function unhideAll() {
    for (const b of bookmarks.value.filter((x) => x.hidden)) await unhideBookmark(b.id);
  }
  /** Add (after `svn info` accepted the address). An existing bookmark is opened instead. */
  async function addBookmark(url: string, name: string): Promise<RepoBookmark | null> {
    const added = await runWithAuth((c) => repoBookmarkAdd(url, name || null, c));
    await loadBookmarks();
    freshBm.value = added.bookmark.id;
    window.setTimeout(() => (freshBm.value = null), 900);
    if (added.existed) pod.result({ wcPath: null, title: () => t("已经有这个仓库的书签"), sub: nameOfBm(added.bookmark), ttl: 4000 });
    else pod.result({ wcPath: null, title: () => t("已添加书签 {name}", { name: nameOfBm(added.bookmark) }), ttl: 4000 });
    return bookmarks.value.find((b) => b.id === added.bookmark.id) ?? added.bookmark;
  }
  async function checkAddress(url: string) {
    return runWithAuth((c) => repoInfo(url.trim(), null, c));
  }

  // ---- the browser view ----
  const gen = ref(0);
  const dir = ref("");
  const rev = ref<number | null>(null);
  const head = ref<number | null>(null);
  const pastDate = ref("");
  const dirs = reactive<Record<string, Dir>>({});
  const open = reactive<Record<string, true>>({});
  const sel = ref<string | null>(null);
  const multi = ref<string[]>([]);
  const anchor = ref<string | null>(null);
  const q = ref("");
  const tab = ref<"pv" | "props" | "hist">("pv");
  const wide = ref<null | "pv" | "blame" | "img">(null);
  const edit = ref<EditRow | null>(null);
  const cmt = ref<CommitPop | null>(null);
  const hi = ref<string | null>(null);
  const fresh = ref<Record<string, number>>({});
  const slide = ref<"" | "in" | "back">("");
  const details = reactive<Record<string, Detail>>({});
  const revMenu = ref<{ x: number; y: number } | null>(null);
  const dlg = shallowRef<Dlg | null>(null);
  const rejection = ref<Rejection | null>(null);
  /** The last delete, for the "恢复" button. */
  const lastDel = ref<{ revision: number; paths: string[] } | null>(null);
  const dropping = ref(false);
  const me = ref("");
  const rootError = ref<CommandError | null>(null);

  const root = computed(() => current.value?.url ?? "");

  /** The account picked with "换个账号登录", per repository root; memory only. */
  const switched = new Map<string, Credentials>();
  /**
   * `runWithAuth`, sending the picked account from the first attempt: svn would otherwise use its
   * saved login again, and the server does not ask for another one when that login only lacks a permission.
   */
  async function net<T>(fn: (c?: Credentials) => Promise<T>): Promise<T> {
    const key = root.value;
    return runWithAuth(async (c) => {
      const picked = c ? undefined : switched.get(key);
      try {
        return await fn(c ?? picked);
      } catch (e) {
        const err = toCommandError(e);
        if (!picked) throw e;
        if (err.kind === "auth_required") switched.delete(key);
        throw err.kind === "authz_denied" ? { ...err, account: picked.username } : e;
      }
    });
  }
  async function switchAccount() {
    const key = root.value;
    const server = urlFor(dir.value).match(/^([a-z+]+:\/\/)(?:[^@/]*@)?([^/]+)/i);
    const picked = await ui.requestAuth({ server: server ? server[1] + server[2] : key, realm: "", username: "" });
    if (!picked || key !== root.value) return;
    switched.set(key, picked);
    me.value = picked.username;
    for (const k of Object.keys(dirs)) delete dirs[k];
    for (const k of Object.keys(open)) delete open[k];
    for (const k of Object.keys(details)) delete details[k];
    sel.value = null;
    multi.value = [];
    await loadHead();
    await readDir(dir.value);
  }
  const past = computed(() => rev.value !== null && rev.value !== head.value);
  const at = computed(() => (past.value ? rev.value : null));
  const urlFor = (p: string) => urlOf(root.value, p);
  /** The address as a person copies it: with @REV when looking at a past revision. */
  const copyUrlOf = (p: string) => `${urlFor(p)}${past.value ? `@${rev.value}` : ""}`;
  const dirState = (p: string): Dir | undefined => dirs[p];
  const first = computed(() => dirs[dir.value]?.phase === "loading" && !dirs[dir.value]?.items.length);

  function entryAt(p: string): RepoEntry | null {
    if (!p) return null;
    return dirs[parentOf(p)]?.items.find((e) => e.name === nameOf(p)) ?? null;
  }
  const selected = computed(() => (sel.value !== null ? entryAt(sel.value) : null));
  const selPaths = computed(() => (multi.value.length > 1 ? multi.value : sel.value ? [sel.value] : []));

  // The rows of the table: one level, plus whatever is expanded below it.
  const rows = computed<Row[]>(() => {
    const out: Row[] = [];
    const E = edit.value;
    const filter = q.value.trim().toLowerCase();
    const walk = (p: string, depth: number) => {
      const d = dirs[p];
      if (!d) return;
      if (E && E.kind === "mkdir" && E.parent === p) out.push({ t: "edit", key: "edit:new", depth, kind: "mkdir", path: joinPath(p, E.val), e: null });
      for (const e of d.items) {
        if (filter && p === dir.value && !e.name.toLowerCase().includes(filter)) continue;
        const ep = joinPath(p, e.name);
        if (E && E.kind === "rename" && E.path === ep) {
          out.push({ t: "edit", key: `edit:${ep}`, depth, kind: "rename", path: ep, e });
          continue;
        }
        const isOpen = e.kind === "dir" && !!open[ep] && !filter;
        out.push({ t: "item", key: ep, path: ep, depth, e, open: isOpen, gone: d.gone.has(e.name) });
        if (isOpen) {
          const sub = dirs[ep];
          if (!sub || (sub.phase === "loading" && !sub.items.length)) {
            if (sub?.slow) out.push({ t: "sk", key: `sk:${ep}:0`, depth: depth + 1, w: 130 }, { t: "sk", key: `sk:${ep}:1`, depth: depth + 1, w: 84 });
          } else if (sub.phase === "error") out.push({ t: "empty", key: `er:${ep}`, depth: depth + 1 });
          else if (!sub.items.length && !(E && E.kind === "mkdir" && E.parent === ep)) out.push({ t: "empty", key: `em:${ep}`, depth: depth + 1 });
          else walk(ep, depth + 1);
        }
      }
    };
    walk(dir.value, 0);
    return out;
  });
  const itemRows = computed(() => rows.value.filter((r): r is Extract<Row, { t: "item" }> => r.t === "item"));
  const levelCount = computed(() => dirs[dir.value]?.items.length ?? 0);
  const foundCount = computed(() => itemRows.value.filter((r) => r.depth === 0).length);

  // ---- reading ----
  const netErr = (e: unknown) => toCommandError(e);

  async function readDir(p: string, opts: { force?: boolean; quiet?: boolean } = {}): Promise<void> {
    const g = gen.value;
    const prev = dirs[p];
    if (prev && prev.phase === "ready" && !opts.force) return;
    if (prev && prev.phase === "loading") return;
    const had = prev && prev.items.length > 0 && prev.phase !== "error";
    const d: Dir = reactive({ phase: had ? "ready" : "loading", items: had ? prev.items : [], error: null, slow: false, refreshing: !!had, gone: prev?.gone ?? new Set<string>() });
    dirs[p] = d;
    const timer = window.setTimeout(() => {
      if (d.phase === "loading") d.slow = true;
    }, 150);
    try {
      const url = urlFor(p);
      const list = await net((c) => repoListAt(url, at.value, c));
      if (g !== gen.value) return;
      d.items = sortEntries(list);
      d.phase = "ready";
      d.refreshing = false;
      if (past.value) {
        try {
          const now = await net((c) => repoListAt(url, null, c));
          const names = new Set(now.map((x) => x.name));
          d.gone = new Set(d.items.filter((x) => !names.has(x.name)).map((x) => x.name));
        } catch {
          d.gone = new Set();
        }
      } else d.gone = new Set();
      if (!opts.quiet && p !== dir.value) {
        const names = d.items.slice(0, 40).map((e) => joinPath(p, e.name));
        const f: Record<string, number> = {};
        names.forEach((n, i) => (f[n] = Math.min(i, 9)));
        fresh.value = { ...fresh.value, ...f };
        window.setTimeout(() => (fresh.value = {}), FRESH_MS);
      }
    } catch (e) {
      if (g !== gen.value) return;
      const err = netErr(e);
      if (had) {
        d.phase = "ready";
        d.refreshing = false;
      } else {
        d.phase = "error";
        d.error = err;
      }
      if (p === dir.value && err.kind === "not_found" && p !== "") {
        // The layer is gone (a past revision before it was made, or someone deleted it): go up.
        delete dirs[p];
        void cd(parentOf(p), { silent: true });
        const itemName = nameOf(p);
        const atRev = rev.value ?? "";
        const isPast = past.value;
        pod.result({ wcPath: null, tone: "info", title: isPast ? () => t("{name} 在 r{rev} 不存在", { name: itemName, rev: atRev }) : () => t("{name} 在服务器上不存在", { name: itemName }), sub: () => t("回到上一层"), ttl: 4000 });
      }
    } finally {
      window.clearTimeout(timer);
      d.slow = false;
    }
  }

  async function loadHead(): Promise<void> {
    const b = current.value;
    if (!b) return;
    const g = gen.value;
    try {
      const info = await net((c) => repoInfo(b.url, null, c));
      if (g === gen.value) head.value = info.revision;
    } catch {
      /* the directory read shows the error */
    }
  }

  async function ensureMe() {
    const b = current.value;
    if (!b) return;
    try {
      const host = new URL(b.url).hostname;
      const list = await svnAuthList();
      me.value = list.find((a) => a.server.includes(host))?.username ?? "";
    } catch {
      me.value = "";
    }
  }

  function resetView(start: string) {
    gen.value++;
    dir.value = start;
    rev.value = null;
    head.value = null;
    pastDate.value = "";
    for (const k of Object.keys(dirs)) delete dirs[k];
    for (const k of Object.keys(open)) delete open[k];
    for (const k of Object.keys(details)) delete details[k];
    sel.value = null;
    multi.value = [];
    anchor.value = null;
    q.value = "";
    wide.value = null;
    edit.value = null;
    cmt.value = null;
    hi.value = null;
    fresh.value = {};
    revMenu.value = null;
    rootError.value = null;
    lastDel.value = null;
    pod.clear("repo-past");
  }

  /** Make a bookmark the current one and read its first level. `start` is a path below the root (the bookmark's own when omitted). */
  async function openBookmark(id: string, opts: { dir?: string; rev?: number | null } = {}) {
    const b = bookmarks.value.find((x) => x.id === id);
    if (!b) return;
    currentId.value = id;
    localStorage.setItem(LAST_KEY, id);
    resetView((opts.dir ?? b.start).replace(/^\/+|\/+$/g, ""));
    void ensureMe();
    await loadHead();
    if (opts.rev && opts.rev !== head.value) await setRev(opts.rev);
    else await readDir(dir.value);
    selectDefault();
  }
  function selectDefault() {
    /* nothing selected at first: the inspector shows the current level */
  }

  async function cd(p: string, o: { silent?: boolean } = {}) {
    if (p === dir.value) return;
    const back = dir.value.startsWith(`${p}/`) || p === "";
    dir.value = p;
    sel.value = null;
    multi.value = [];
    q.value = "";
    edit.value = null;
    cmt.value = null;
    wide.value = null;
    if (!o.silent) {
      slide.value = back ? "back" : "in";
      window.setTimeout(() => (slide.value = ""), 260);
    }
    await readDir(p);
  }
  const up = () => (dir.value ? cd(parentOf(dir.value)) : Promise.resolve());

  async function toggle(p: string, force?: boolean) {
    const on = force ?? !open[p];
    if (on) {
      open[p] = true;
      await readDir(p);
    } else delete open[p];
  }

  async function refresh() {
    const paths = [dir.value, ...Object.keys(open).filter((p) => dirs[p])];
    await loadHead();
    await Promise.all(paths.map((p) => readDir(p, { force: true, quiet: true })));
    if (sel.value) void loadDetail(sel.value, true);
  }
  async function retryRoot() {
    delete dirs[dir.value];
    await loadHead();
    await readDir(dir.value);
  }

  // ---- selection ----
  function select(p: string | null, o: { additive?: boolean; range?: boolean } = {}) {
    const order = itemRows.value.map((r) => r.path);
    if (p !== null && o.range && anchor.value && order.includes(anchor.value)) {
      const a = order.indexOf(anchor.value);
      const b = order.indexOf(p);
      multi.value = order.slice(Math.min(a, b), Math.max(a, b) + 1);
      sel.value = p;
    } else if (p !== null && o.additive) {
      const cur = multi.value.length ? multi.value : sel.value ? [sel.value] : [];
      multi.value = cur.includes(p) ? cur.filter((x) => x !== p) : [...cur, p];
      sel.value = multi.value.includes(p) ? p : (multi.value[multi.value.length - 1] ?? null);
      anchor.value = p;
    } else {
      multi.value = [];
      sel.value = p;
      anchor.value = p;
    }
    if (sel.value !== null && multi.value.length < 2) void loadDetail(sel.value);
    if (wide.value && sel.value === null) wide.value = null;
  }
  const clearMulti = () => {
    multi.value = sel.value ? [sel.value] : [];
    if (multi.value.length < 2) multi.value = [];
  };

  // ---- the item in the inspector ----
  const detailKey = (p: string) => `${rev.value ?? "h"}:${p}`;
  function detailOf(p: string): Detail {
    const k = detailKey(p);
    if (!details[k]) details[k] = reactive(emptyDetail());
    return details[k];
  }
  const target = computed(() => (sel.value !== null ? sel.value : dir.value));
  const targetEntry = computed(() => (sel.value !== null ? selected.value : null));
  const targetDetail = computed(() => detailOf(target.value));
  const targetIsDir = computed(() => (sel.value !== null ? selected.value?.kind === "dir" : true));

  async function loadDetail(p: string, force = false) {
    const g = gen.value;
    const d = detailOf(p);
    const url = urlFor(p);
    const isDir = p === "" || entryAt(p)?.kind === "dir" || p === dir.value;
    // The inspector counts what is in a folder: read it even when it was never expanded in the table.
    if (isDir && p !== dir.value) void readDir(p, { force, quiet: true });
    if (force || d.logPhase === "idle") {
      d.logPhase = "loading";
      try {
        const log = await net((c) => repoLog(url, { rev: at.value, limit: d.logLimit, credentials: c }));
        if (g !== gen.value) return;
        d.log = log;
        d.logMore = log.length >= d.logLimit;
        d.logPhase = "ready";
      } catch {
        d.logPhase = "error";
      }
    }
    if (!isDir && tab.value === "pv" && (force || d.catPhase === "idle")) void loadCat(p, force);
    if ((tab.value === "props" || isDir) && (force || d.propsPhase === "idle")) void loadProps(p, force);
  }
  async function loadProps(p: string, force = false) {
    const g = gen.value;
    const d = detailOf(p);
    if (!force && d.propsPhase !== "idle") return;
    d.propsPhase = "loading";
    try {
      const list = await net((c) => repoProps(urlFor(p), at.value, c));
      if (g !== gen.value) return;
      d.props = list;
      d.propsPhase = "ready";
    } catch {
      d.propsPhase = "error";
    }
  }
  async function loadCat(p: string, force = false) {
    const g = gen.value;
    const d = detailOf(p);
    if (!force && d.catPhase !== "idle") return;
    d.catPhase = "loading";
    const isImg = /\.(png|jpe?g|gif|webp|svg)$/i.test(p);
    try {
      const cat = await net((c) => repoCat(urlFor(p), at.value, isImg ? IMAGE_MAX : PREVIEW_MAX, c));
      if (g !== gen.value) return;
      d.cat = cat;
      d.catPhase = "ready";
    } catch (e) {
      if (g !== gen.value) return;
      d.catErr = netErr(e).message;
      d.catPhase = "error";
    }
  }
  async function loadMoreLog(p: string) {
    const d = detailOf(p);
    d.logLimit += 20;
    await loadDetail(p, true);
  }
  async function loadBlame(p: string) {
    const g = gen.value;
    const d = detailOf(p);
    if (d.blamePhase === "loading" || d.blamePhase === "ready") return;
    d.blamePhase = "loading";
    try {
      const lines = await net((c) => repoBlame(urlFor(p), at.value, c));
      if (g !== gen.value) return;
      d.blame = lines;
      d.blamePhase = "ready";
    } catch (e) {
      if (g !== gen.value) return;
      const err = netErr(e);
      d.blameErr = err.kind === "binary" ? t("二进制文件，无法逐行追溯") : err.message;
      d.blamePhase = "error";
    }
  }
  function setTab(item: "pv" | "props" | "hist") {
    tab.value = item;
    void loadDetail(target.value);
    if (item === "props") void loadProps(target.value);
  }
  function setWide(m: null | "pv" | "blame" | "img") {
    wide.value = m;
    if (m === "blame" && sel.value) void loadBlame(sel.value);
    if (m === "pv" && sel.value) void loadCat(sel.value);
    if (m === "img" && sel.value) void loadDetail(sel.value);
  }

  // ---- looking at a past revision ----
  async function setRev(n: number | null): Promise<string | null> {
    revMenu.value = null;
    if (head.value === null) await loadHead();
    if (n !== null && head.value !== null && n > head.value) return t("版本 {n} 还不存在，最新是 r{value}", { n, value: head.value });
    if (n !== null && n < 1) return t("版本号要大于 0");
    const next = n !== null && n !== head.value ? n : null;
    if (next === rev.value) return null;
    gen.value++;
    rev.value = next;
    edit.value = null;
    cmt.value = null;
    multi.value = [];
    const keep = [dir.value, ...Object.keys(open)];
    for (const k of Object.keys(dirs)) delete dirs[k];
    for (const k of Object.keys(details)) delete details[k];
    if (next === null) {
      pod.clear("repo-past");
      pastDate.value = "";
    } else {
      try {
        const info = await net((c) => repoInfo(root.value, next, c));
        pastDate.value = info.last_changed_date ?? "";
      } catch {
        pastDate.value = "";
      }
      announcePast();
    }
    await Promise.all(keep.filter((p) => p === dir.value || open[p]).map((p) => readDir(p, { quiet: true })));
    if (sel.value && !entryAt(sel.value)) sel.value = null;
    if (sel.value) void loadDetail(sel.value);
    return null;
  }
  function announcePast() {
    if (rev.value === null) return;
    const atRev = rev.value;
    const date = pastDate.value;
    pod.past({
      id: "repo-past",
      title: () => t("正在看 r{value} 的样子", { value: atRev }),
      sub: () => t("{date}，只读", { date: dayText(date) }),
      buttons: [{ label: () => t("回到最新"), kind: "primary", run: () => void setRev(null) }],
    });
  }
  const backToLatest = () => void setRev(null);
  function dayText(iso: string): string {
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "" : monthDay(d);
  }
  const pastDay = computed(() => dayText(pastDate.value));

  // ---- changes on the server ----
  function flash(p: string | null) {
    hi.value = p;
    if (p) window.setTimeout(() => hi.value === p && (hi.value = null), 1600);
  }
  async function afterChange(res: RepoEditResult, o: AfterOpts = {}) {
    head.value = res.revision;
    const paths = new Set([dir.value, ...Object.keys(open).filter((p) => dirs[p]), ...(o.reload ?? [])]);
    if (o.goto !== undefined && o.goto !== dir.value) {
      await cd(o.goto);
    }
    await Promise.all([...paths].filter((p) => dirs[p] || p === dir.value).map((p) => readDir(p, { force: true, quiet: true })));
    if (o.select !== undefined) {
      if (o.select) {
        const par = parentOf(o.select);
        if (par !== dir.value && par) {
          const chain: string[] = [];
          let c = par;
          while (c && c !== dir.value && c.startsWith(dir.value ? `${dir.value}/` : "")) {
            chain.unshift(c);
            c = parentOf(c);
          }
          for (const x of chain) await toggle(x, true);
        }
        select(o.select);
        flash(o.select);
      } else select(null);
    }
    if (sel.value) void loadDetail(sel.value, true);
  }

  async function userFor(): Promise<string> {
    if (!me.value) await ensureMe();
    return me.value;
  }

  /** Run one change as a commit: the pod shows it running, the result, or why not. */
  async function runEdit(spec: {
    running: LiveText;
    cmd: string;
    what: string;
    msg: string;
    target: string;
    call: (cred?: Parameters<Parameters<typeof runWithAuth>[0]>[0]) => Promise<RepoEditResult>;
    done: (r: RepoEditResult) => { title: LiveText; sub?: LiveText; buttons?: PodButtonInput[] };
    after?: AfterOpts | ((r: RepoEditResult) => AfterOpts);
    onFail?: (err: CommandError) => void;
    retry?: () => void;
    /** 「没能…」, the start of the three failure titles. */
    failed: LiveText;
  }): Promise<RepoEditResult | null> {
    const id = pod.task({ id: "repo-run", wcPath: null, title: spec.running, sub: spec.cmd });
    try {
      const res = await net(spec.call);
      pod.clear(id);
      const after = typeof spec.after === "function" ? spec.after(res) : spec.after;
      await afterChange(res, after);
      const d = spec.done(res);
      pod.result({ id: "repo-done", wcPath: null, tone: "ok", title: d.title, sub: d.sub ?? (() => t("r{revision}，已提交到服务器", { revision: res.revision })), buttons: d.buttons ?? [], ttl: 6000, ...postCommitPod(res, () => t("{title}，r{revision}", { title: readText(d.title), revision: res.revision }), d.buttons) });
      return res;
    } catch (e) {
      pod.clear(id);
      const err = netErr(e);
      spec.onFail?.(err);
      if (isRejection(err)) {
        rejection.value = {
          kind: err.kind === "authz_denied" ? "authz" : "hook",
          message: err.message,
          hook: err.hook_output ?? "", hookName: err.hook_name ?? null, fault: err.hook_fault ?? null,
          what: spec.what,
          msg: spec.msg,
          target: `/${spec.target}`.replace(/\/+$/, "") || "/",
          user: await userFor(),
          retry: spec.retry ?? null,
        };
        pod.result({
          id: "repo-rej",
          wcPath: null,
          tone: "err",
          persistent: true,
          title: () => t("{failed}：服务器拒绝了", { failed: readText(spec.failed) }),
          sub: () => t("服务器上什么都没有改"),
          buttons: [{ label: () => t("查看原因"), kind: "secondary", run: () => (dlg.value = { kind: "reject" }) }],
        });
      } else if (isStale(err)) {
        await refresh();
        pod.result({
          id: "repo-stale",
          wcPath: null,
          tone: "warn",
          persistent: true,
          title: () => t("{failed}：这一层刚被别人改过", { failed: readText(spec.failed) }),
          sub: () => t("已刷新。确认后再提交一次"),
          buttons: spec.retry ? [{ label: () => t("再提交一次"), kind: "secondary", run: spec.retry }] : [],
        });
      } else {
        pod.result({
          id: "repo-fail",
          wcPath: null,
          tone: "err",
          persistent: true,
          title: spec.failed,
          sub: firstLine(err.message),
          buttons: spec.retry ? [{ label: () => t("重试"), kind: "secondary", run: spec.retry }] : [],
        });
      }
      return null;
    }
  }

  // -- new directory / rename (an edit row, then the message pop) --
  function startMkdir(parent?: string) {
    if (past.value) return;
    const p = parent ?? dir.value;
    cmt.value = null;
    if (p !== dir.value) {
      open[p] = true;
      void readDir(p);
      select(p);
    } else select(null);
    edit.value = { kind: "mkdir", parent: p, path: "", val: t("新建目录"), err: "", busy: false };
  }
  function startRename(p: string) {
    if (past.value || !entryAt(p)) return;
    cmt.value = null;
    select(p);
    edit.value = { kind: "rename", parent: parentOf(p), path: p, val: nameOf(p), err: "", busy: false };
  }
  function cancelEdit() {
    edit.value = null;
    cmt.value = null;
  }
  function siblingsOf(parent: string): string[] {
    return (dirs[parent]?.items ?? []).map((e) => e.name);
  }
  /** Enter in the edit row: check the name, then ask for the message. */
  function submitEdit() {
    const E = edit.value;
    if (!E || E.busy) return;
    const current = E.kind === "rename" ? nameOf(E.path) : "";
    if (E.kind === "rename" && E.val === current) return cancelEdit();
    const chk = checkName(E.val.trim(), current, siblingsOf(E.parent));
    if (chk.kind === "error") {
      const isDir = (dirs[E.parent]?.items.find((x) => x.name.toLowerCase() === E.val.trim().toLowerCase())?.kind ?? "dir") === "dir";
      E.err = chk.taken ? (isDir ? t("这一层已经有叫 {name} 的目录", { name: E.val.trim() }) : t("这一层已经有叫 {name} 的文件", { name: E.val.trim() })) : chk.text;
      return;
    }
    E.val = E.val.trim();
    E.err = "";
    const full = joinPath(E.parent, E.val);
    if (E.kind === "mkdir") cmt.value = { kind: "mkdir", what: t("新建目录"), detail: full, msg: t("新建目录 {name}", { name: rel(full) || E.val }), busy: false, err: "" };
    else cmt.value = { kind: "rename", what: t("改名"), detail: `${current} → ${E.val}`, msg: t("{current} 改名为 {val}", { current, val: E.val }), busy: false, err: "" };
  }
  async function commitEdit() {
    const E = edit.value;
    const C = cmt.value;
    if (!E || !C || C.busy) return;
    const msg = C.msg.trim();
    if (!msg) {
      C.err = t("提交说明不能为空");
      return;
    }
    C.busy = true;
    E.busy = true;
    const full = joinPath(E.parent, E.val);
    const oldPath = E.path;
    const run = () => {
      if (E.kind === "mkdir") {
        return runEdit({
          running: () => t("正在新建目录 {val}", { val: E.val }),
          cmd: "svn mkdir URL -m",
          what: t("新建目录 {full}", { full }),
          msg,
          target: E.parent,
          failed: () => t("没能新建目录"),
          call: (c) => repoMkdir(urlFor(full), msg, false, c),
          after: { select: full },
          done: (r) => ({ title: () => t("已新建目录 {val}", { val: E.val }), sub: () => t("r{revision}，已提交到服务器", { revision: r.revision }), buttons: [{ label: () => t("复制地址"), kind: "link", run: () => void copyUrl(full) }] }),
          retry: () => {
            if (C) C.busy = false;
            commitEdit();
          },
          onFail: () => {
            C.busy = false;
            E.busy = false;
          },
        });
      }
      return runEdit({
        running: () => t("正在改名为 {val}", { val: E.val }),
        cmd: "svn move URL URL -m",
        what: t("改名 {name} → {val}", { name: nameOf(oldPath), val: E.val }),
        msg,
        target: E.parent,
        failed: () => t("没能改名"),
        call: (c) => repoMove([urlFor(oldPath)], urlFor(full), msg, false, c),
        after: { select: full },
        done: (r) => ({ title: () => t("已改名为 {val}", { val: E.val }), sub: () => t("r{revision}，已提交到服务器", { revision: r.revision }), buttons: [{ label: () => t("复制地址"), kind: "link", run: () => void copyUrl(full) }] }),
        retry: () => {
          C.busy = false;
          void commitEdit();
        },
        onFail: () => {
          C.busy = false;
          E.busy = false;
        },
      });
    };
    const res = await run();
    if (res) {
      edit.value = null;
      cmt.value = null;
    } else {
      // the edit row stays so the name or message can be fixed and tried again
      C.busy = false;
      E.busy = false;
    }
  }

  // -- delete --
  async function doDelete(paths: string[], msg: string) {
    const list = [...paths];
    dlg.value = null;
    const prev = head.value ?? 0;
    const res = await runEdit({
      running: list.length === 1 ? () => t("正在删除 {name}", { name: nameOf(list[0]) }) : () => t("正在删除 {n} 项", { n: list.length }),
      cmd: "svn delete URL… -m",
      what: list.length === 1 ? t("删除 {name}", { name: list[0] }) : t("删除 {n} 项", { n: list.length }),
      msg,
      target: parentOf(list[0]),
      failed: () => t("没能删除"),
      call: (c) => repoDelete(list.map(urlFor), msg, c),
      after: { select: null },
      done: (r) => ({
        title: list.length === 1 ? () => t("已删除 {name}", { name: nameOf(list[0]) }) : () => t("已删除 {n} 项", { n: list.length }),
        sub: () => t("r{revision}，还在历史里", { revision: r.revision }),
        buttons: [{ label: () => t("恢复"), kind: "secondary", run: () => void restoreDeleted() }],
      }),
      retry: () => void doDelete(list, msg),
    });
    if (res) lastDel.value = { revision: res.revision, paths: list };
    else void prev;
  }
  async function restoreDeleted() {
    const L = lastDel.value;
    if (!L) return;
    const byParent = new Map<string, string[]>();
    for (const p of L.paths) byParent.set(parentOf(p), [...(byParent.get(parentOf(p)) ?? []), p]);
    for (const [parent, list] of byParent) {
      const msg = t("恢复 {name}", { name: list.length === 1 ? nameOf(list[0]) : listText(list.map(nameOf)) });
      const res = await runEdit({
        running: list.length === 1 ? () => t("正在恢复 {name}", { name: nameOf(list[0]) }) : () => t("正在恢复 {n} 项", { n: list.length }),
        cmd: `svn copy URL@${L.revision - 1} URL -m`,
        what: msg,
        msg,
        target: parent,
        failed: () => t("没能恢复"),
        call: (c) => repoCopy({ sources: list.map(urlFor), dest: urlFor(parent), intoDir: true, rev: L.revision - 1, message: msg, credentials: c }),
        after: { select: list[0], reload: [parent] },
        done: (r) => ({ title: list.length === 1 ? () => t("已恢复 {name}", { name: nameOf(list[0]) }) : () => t("已恢复 {n} 项", { n: list.length }), sub: () => t("r{revision}，从 r{revision2} 复制回来", { revision: r.revision, revision2: L.revision - 1 }) }),
        retry: () => void restoreDeleted(),
      });
      if (res) lastDel.value = null;
    }
  }

  // -- move / copy (also branch and tag) --
  async function doMove(paths: string[], destDir: string, msg: string, copy: boolean) {
    const list = [...paths];
    dlg.value = null;
    const first = list[0];
    const to = joinPath(destDir, nameOf(first));
    await runEdit({
      running: copy
        ? list.length === 1 ? () => t("正在复制 {name}", { name: nameOf(first) }) : () => t("正在复制 {n} 项", { n: list.length })
        : list.length === 1 ? () => t("正在移动 {name}", { name: nameOf(first) }) : () => t("正在移动 {n} 项", { n: list.length }),
      cmd: copy ? "svn copy URL… URL -m" : "svn move URL… URL -m",
      what: copy
        ? list.length === 1 ? t("复制 {name} 到 {dest}", { name: first, dest: destDir || t("根目录") }) : t("复制 {n} 项 到 {dest}", { n: list.length, dest: destDir || t("根目录") })
        : list.length === 1 ? t("移动 {name} 到 {dest}", { name: first, dest: destDir || t("根目录") }) : t("移动 {n} 项 到 {dest}", { n: list.length, dest: destDir || t("根目录") }),
      msg,
      target: destDir,
      failed: copy ? () => t("没能复制") : () => t("没能移动"),
      call: (c) =>
        copy
          ? repoCopy({ sources: list.map(urlFor), dest: urlFor(destDir), intoDir: true, rev: at.value, message: msg, credentials: c })
          : repoMove(list.map(urlFor), urlFor(destDir), msg, true, c),
      after: { select: to, reload: [destDir] },
      done: (r) => ({ title: copy ? () => t("已复制到 {dest}", { dest: nameOf(destDir) || t("根目录") }) : () => t("已移动到 {dest}", { dest: nameOf(destDir) || t("根目录") }), sub: () => t("r{revision}，已提交到服务器", { revision: r.revision }) }),
      retry: () => void doMove(list, destDir, msg, copy),
    });
  }
  async function doCopy(o: { path: string; as: "copy" | "branch" | "tag"; dir: string; name: string; msg: string }) {
    dlg.value = null;
    const to = joinPath(o.dir, o.name);
    const by = <T,>(branch: T, tag: T, copy: T): T => (o.as === "branch" ? branch : o.as === "tag" ? tag : copy);
    const srcRev = rev.value ?? head.value;
    await runEdit({
      running: () => by(t("正在创建分支 {name}", { name: o.name }), t("正在创建标签 {name}", { name: o.name }), t("正在复制 {name}", { name: o.name })),
      cmd: `svn copy URL@${srcRev ?? "HEAD"} URL -m`,
      what: by(t("创建分支 {name}", { name: to }), t("创建标签 {name}", { name: to }), t("复制 {name}", { name: to })),
      msg: o.msg,
      target: o.dir,
      failed: () => by(t("没能创建分支"), t("没能创建标签"), t("没能复制")),
      call: (c) => repoCopy({ sources: [urlFor(o.path)], dest: urlFor(to), rev: at.value, kind: o.as, message: o.msg, parents: o.as !== "copy", credentials: c }),
      after: () => ({ goto: parentOf(to), select: to, reload: [parentOf(to)] }),
      done: (r) => ({
        title: () => by(t("已创建分支 {name}", { name: o.name }), t("已创建标签 {name}", { name: o.name }), t("已复制为 {name}", { name: o.name })),
        sub: () => t("r{revision}，从 /{path} r{srcRev} 复制", { revision: r.revision, path: o.path, srcRev: srcRev ?? "" }),
        buttons:
          o.as !== "copy"
            ? [
                { label: () => t("检出…"), kind: "secondary", run: () => openCheckout(to) },
                { label: () => t("复制地址"), kind: "link", run: () => void copyUrl(to) },
              ]
            : [{ label: () => t("复制地址"), kind: "link", run: () => void copyUrl(to) }],
      }),
      retry: () => void doCopy(o),
    });
    // The new name is in the past revision's view no more: after a branch or tag the browser goes back to the latest.
    if (past.value) void setRev(null);
  }

  // -- lock --
  async function doLock(path: string, comment: string, steal: boolean) {
    dlg.value = null;
    const id = pod.task({ id: "repo-run", wcPath: null, title: () => t("正在给 {name} 加锁", { name: nameOf(path) }), sub: "svn lock URL" });
    try {
      await net((c) => repoLock(urlFor(path), comment, steal, c));
      pod.clear(id);
      await readDir(parentOf(path), { force: true, quiet: true });
      void loadDetail(path, true);
      pod.result({ wcPath: null, title: steal ? () => t("已抢到 {name} 的锁", { name: nameOf(path) }) : () => t("已给 {name} 加锁", { name: nameOf(path) }), ttl: 4000 });
    } catch (e) {
      pod.clear(id);
      const err = netErr(e);
      if (err.kind === "locked_by_other" && !steal) {
        dlg.value = { kind: "break", path, owner: err.owner ?? t("别人"), comment: err.comment ?? "" };
        return;
      }
      pod.result({ wcPath: null, tone: "err", persistent: true, title: () => t("没能给 {name} 加锁", { name: nameOf(path) }), sub: firstLine(err.message) });
    }
  }
  async function doUnlock(path: string, force: boolean) {
    dlg.value = null;
    const id = pod.task({ id: "repo-run", wcPath: null, title: () => t("正在给 {name} 解锁", { name: nameOf(path) }), sub: force ? "svn unlock --force URL" : "svn unlock URL" });
    try {
      await net((c) => repoUnlock(urlFor(path), force, c));
      pod.clear(id);
      await readDir(parentOf(path), { force: true, quiet: true });
      void loadDetail(path, true);
      pod.result({ wcPath: null, title: () => t("已给 {name} 解锁", { name: nameOf(path) }), ttl: 4000 });
    } catch (e) {
      pod.clear(id);
      const err = netErr(e);
      if (err.kind === "locked_by_other" && !force) {
        dlg.value = { kind: "break", path, owner: err.owner ?? t("别人"), comment: err.comment ?? "" };
        return;
      }
      pod.result({ wcPath: null, tone: "err", persistent: true, title: () => t("没能给 {name} 解锁", { name: nameOf(path) }), sub: firstLine(err.message) });
    }
  }

  // -- import / export --
  const importPreview = ref<{ phase: "idle" | "loading" | "ready" | "error"; data: ImportPreview | null; err: string }>({ phase: "idle", data: null, err: "" });
  async function previewImport(local: string, noIgnore: boolean) {
    importPreview.value = { phase: "loading", data: importPreview.value.data, err: "" };
    try {
      const data = await svnImportPreview(local, null, noIgnore);
      importPreview.value = { phase: "ready", data, err: "" };
    } catch (e) {
      importPreview.value = { phase: "error", data: null, err: netErr(e).message };
    }
  }
  async function doImport(o: { local: string; dest: string; name: string; msg: string; noIgnore: boolean; files: number }) {
    dlg.value = null;
    const to = joinPath(o.dest, o.name);
    const id = pod.task({
      id: "repo-run",
      wcPath: null,
      title: () => t("正在导入 {name}", { name: o.name }),
      sub: `0 / ${o.files}`,
      progress: 0,
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("import").catch(() => undefined) }],
    });
    let off: (() => void) | null = null;
    off = await onSvnProgress((p) => {
      if (p.op !== "import") return;
      const n = p.files_done ?? 0;
      const file = p.line.replace(/^\S+\s+/, "").split("/").pop() ?? "";
      pod.progress(id, o.files ? Math.min(99, Math.round((n / o.files) * 100)) : null, () => t("{file}　{n} / {files}", { file, n, files: o.files }));
    });
    try {
      const res = await net((c) => svnImport(o.local, urlFor(to), o.msg, o.noIgnore, c));
      off?.();
      pod.clear(id);
      await afterChange({ revision: res.revision, urls: [urlFor(to)] }, { select: to, reload: [o.dest] });
      pod.result({
        id: "repo-done",
        wcPath: null,
        title: () => t("已导入 {files} 个文件到 {dest}", { files: res.files, dest: `${o.dest ? `${nameOf(o.dest)}/` : ""}${o.name}` }),
        sub: `r${res.revision}`,
        buttons: [
          { label: () => t("检出…"), kind: "secondary", run: () => openCheckout(to) },
          { label: () => t("复制地址"), kind: "link", run: () => void copyUrl(to) },
        ],
        ttl: 6000,
        ...postCommitPod(res, () => t("已导入 {files} 个文件，r{revision}", { files: res.files, revision: res.revision })),
      });
    } catch (e) {
      off?.();
      pod.clear(id);
      const err = netErr(e);
      if (err.kind === "cancelled") {
        pod.result({ wcPath: null, title: () => t("已取消导入"), sub: () => t("服务器上什么都没有改"), ttl: 4000 });
        return;
      }
      if (isRejection(err)) {
        rejection.value = { kind: err.kind === "authz_denied" ? "authz" : "hook", message: err.message, hook: err.hook_output ?? "", hookName: err.hook_name ?? null, fault: err.hook_fault ?? null, what: t("导入 {name} 到 {dest}", { name: o.name, dest: o.dest || t("根目录") }), msg: o.msg, target: `/${o.dest}`, user: await userFor(), retry: null };
        pod.result({ id: "repo-rej", wcPath: null, tone: "err", persistent: true, title: () => t("没能导入：服务器拒绝了"), sub: () => t("服务器上什么都没有改"), buttons: [{ label: () => t("查看原因"), kind: "secondary", run: () => (dlg.value = { kind: "reject" }) }] });
        return;
      }
      pod.result({ wcPath: null, tone: "err", persistent: true, title: () => t("没能导入"), sub: firstLine(err.message) });
    }
  }
  async function doExport(o: { url: string; rev: number | null; dest: string; ignoreExternals: boolean; file: boolean; name: string }) {
    dlg.value = null;
    const id = pod.task({
      id: "repo-run",
      wcPath: null,
      title: () => t("正在导出 {name}", { name: o.name }),
      sub: "svn export",
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("export").catch(() => undefined) }],
    });
    const off = await onSvnProgress((p) => {
      if (p.op !== "export") return;
      pod.progress(id, null, () => t("{name}　{files_done} 个文件", { name: p.line.replace(/^\S+\s+/, "").split("/").pop() ?? "", files_done: p.files_done ?? 0 }));
    });
    try {
      const res = await net((c) => svnExport(o.url, o.dest, { rev: o.rev, ignoreExternals: o.ignoreExternals, credentials: c }));
      off();
      pod.clear(id);
      pod.result({
        id: "repo-done",
        wcPath: null,
        title: () => t("已导出到 {dest}", { dest: o.dest }),
        sub: o.file ? undefined : res.revision ? () => t("r{revision}，{files} 个文件", { revision: res.revision ?? "", files: res.files }) : () => t("{files} 个文件", { files: res.files }),
        buttons: [{ label: () => t("在{app}中显示", { app: fileManagerWord() }), kind: "secondary", run: () => void revealInFolder(o.dest) }],
        ttl: 6000,
      });
    } catch (e) {
      off();
      pod.clear(id);
      const err = netErr(e);
      if (err.kind === "cancelled") pod.result({ wcPath: null, title: () => t("已取消导出"), sub: () => t("已写出的文件已删除"), ttl: 4000 });
      else pod.result({ wcPath: null, tone: "err", persistent: true, title: () => t("没能导出"), sub: firstLine(err.message) });
    }
  }
  const fileManagerWord = () => (navigator.userAgent.includes("Windows") ? t("资源管理器") : t("访达"));
  /** "用默认程序打开": temporary copies of the revision being looked at. Folders are left out. */
  async function openWithApp(paths: string[]) {
    const targets = paths.flatMap((p) => {
      const e = entryAt(p);
      return e?.kind === "file" ? [{ name: e.name, url: urlFor(p), rev: at.value ?? head.value ?? e.rev, net }] : [];
    });
    await useOpenFileStore().open(targets);
  }

  // -- checkout (the existing dialog, with the address fixed and a depth) --
  function openCheckout(p?: string, o: { rev?: number | null } = {}) {
    const b = current.value;
    if (!b) return;
    const path = p ?? (sel.value !== null && selected.value?.kind === "dir" ? sel.value : dir.value);
    const name = !path ? nameOfBm(b) : nameOf(path);
    ui.openCheckout();
    ui.checkout.url = past.value || o.rev ? urlFor(path) : urlFor(path);
    ui.checkout.fixedUrl = true;
    ui.checkout.title = t("检出 {name}", { name });
    ui.checkout.nameHint = name;
    ui.checkout.depth = "infinity";
    ui.checkout.fromRepo = true;
    const r = o.rev ?? (past.value ? rev.value : null);
    ui.checkout.revMode = r ? "rev" : "head";
    ui.checkout.rev = r ? String(r) : "";
    ui.checkout.headRev = head.value;
  }

  // ---- small things ----
  async function copyUrl(p: string) {
    await copyText(copyUrlOf(p));
    pod.result({ wcPath: null, title: () => t("已复制地址"), sub: copyUrlOf(p), ttl: 2200 });
  }
  function openDialog(d: Dlg) {
    dlg.value = d;
  }
  function closeDialog() {
    dlg.value = null;
  }

  /** From a working copy: open the bookmark of its repository, at the place the working copy sits. */
  async function openForWorkspace(path: string) {
    if (!loaded.value) await loadBookmarks();
    const b = bookmarks.value.find((x) => x.workspaces.some((w) => w.path === path));
    if (!b) {
      pod.result({ wcPath: null, tone: "info", title: () => t("这个工作副本的仓库还没有书签"), ttl: 4000 });
      return null;
    }
    const w = ws.list.find((x) => x.path === path);
    let start = b.start;
    if (w?.url && w.url.startsWith(b.url)) {
      try {
        start = decodeURIComponent(w.url.slice(b.url.length));
      } catch {
        start = w.url.slice(b.url.length);
      }
    }
    if (b.hidden) await unhideBookmark(b.id);
    await openBookmark(b.id, { dir: start });
    return b;
  }
  const bookmarkOfWorkspace = (path: string) => bookmarks.value.find((x) => x.workspaces.some((w) => w.path === path)) ?? null;

  const view = { dir, rev, head };
  void nextTick;
  return {
    // bookmarks
    bookmarks,
    loaded,
    folded,
    currentId,
    renaming,
    freshBm,
    current,
    shown,
    hiddenCount,
    groups,
    hue,
    bmHue,
    nameOfBm,
    setFold,
    loadBookmarks,
    renameBookmark,
    removeBookmark,
    hideBookmark,
    unhideBookmark,
    unhideAll,
    addBookmark,
    checkAddress,
    openBookmark,
    setBookmarkUrl,
    openForWorkspace,
    bookmarkOfWorkspace,
    // view
    view,
    dir,
    rev,
    head,
    past,
    pastDay,
    dirs,
    open,
    sel,
    multi,
    anchor,
    q,
    tab,
    wide,
    edit,
    cmt,
    hi,
    fresh,
    slide,
    details,
    revMenu,
    dlg,
    rejection,
    dropping,
    me,
    root,
    first,
    rows,
    itemRows,
    levelCount,
    foundCount,
    selected,
    selPaths,
    target,
    targetEntry,
    targetDetail,
    targetIsDir,
    dirState,
    entryAt,
    urlFor,
    copyUrlOf,
    readDir,
    cd,
    up,
    toggle,
    refresh,
    retryRoot,
    switchAccount,
    select,
    clearMulti,
    detailOf,
    loadDetail,
    loadProps,
    loadCat,
    loadMoreLog,
    loadBlame,
    setTab,
    setWide,
    setRev,
    backToLatest,
    startMkdir,
    startRename,
    cancelEdit,
    submitEdit,
    commitEdit,
    doDelete,
    restoreDeleted,
    doMove,
    doCopy,
    doLock,
    doUnlock,
    importPreview,
    previewImport,
    doImport,
    doExport,
    openWithApp,
    openCheckout,
    copyUrl,
    openDialog,
    closeDialog,
    copyMessage,
    rootError,
  };
});
