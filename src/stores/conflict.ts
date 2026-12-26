import { defineStore } from "pinia";
import { computed, reactive, ref } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import {
  svnConflictDetail,
  svnLog,
  svnResolve,
  svnResolveBlocks,
  svnResolveProp,
  svnResolveTree,
  toCommandError,
} from "../api/svn";
import type { BlockChoice, CommandError, ConflictDetail, ResolveAccept, SvnLogEntry, TreeChoice } from "../api/types";
import { plat, type BlockMode } from "../utils/conflict";
import { categoryOf } from "../utils/wc";
import { useTmStore } from "./timemachine";
import { useToastStore } from "./toast";
import { useWcStore } from "./wc";
import { useWsViewStore } from "./wsView";
import { t, type LiveText } from "../i18n";

export interface BlockSel {
  mode: BlockMode;
  /** The edited text for `manual`. */
  text: string;
  /** Base version section open. */
  baseOpen: boolean;
}

export interface PropSel {
  pick: "mine" | "theirs" | "base" | "manual" | null;
  value: string;
}

export interface FileState {
  detail: ConflictDetail | null;
  phase: "loading" | "ready" | "error";
  error: CommandError | null;
  sel: BlockSel[];
  editing: { index: number; text: string; prev: BlockSel } | null;
  /** The block keys and the up / down buttons act on. */
  current: number;
  save: "idle" | "saving" | "failed";
  saveError: string;
  /** The local snapshot could not be written, so nothing was resolved: the confirm dialog shows it with "不存快照，仍要…". */
  snapFail: string;
  /** The save failed because the file changed on disk: only "reopen" helps. */
  stale: boolean;
  props: Record<string, PropSel>;
  treeChoice: TreeChoice | null;
  binChoice: "mine" | "theirs" | null;
  /** Something was changed by hand: blocks animate when they change state (not on first show). */
  fx: boolean;
}

export interface ServerInfo {
  revision: number;
  author: string;
  message: string;
  date: string;
}

const keyOf = (wc: string, file: string) => `${wc}\u0000${file}`;

function blankState(): FileState {
  return {
    detail: null,
    phase: "loading",
    error: null,
    sel: [],
    editing: null,
    current: 0,
    save: "idle",
    saveError: "",
    snapFail: "",
    stale: false,
    props: {},
    treeChoice: null,
    binChoice: null,
    fx: false,
  };
}

/** What the user has done in the conflict panel, per working copy and file. Memory only. */
export const useConflictStore = defineStore("conflict", () => {
  const files = reactive<Record<string, FileState>>({});
  /** A resolution is being written right now. */
  const saving = computed(() => Object.values(files).some((f) => f.save === "saving"));
  const servers = reactive<Record<string, ServerInfo | null>>({});
  /** Short-lived green tags in the file list after a conflict was resolved this session. */
  const resolvedTags = reactive<Record<string, string>>({});
  /** Files whose save went through and whose status is being re-read: the page already shows them as resolved. */
  const settling = reactive<Record<string, boolean>>({});
  /** The green banner after the last conflict is gone. */
  const done = ref<{ path: string; total: number } | null>(null);
  /** Most conflicts seen at once per working copy (the "全部 N 个冲突已解决" number). */
  const baseline: Record<string, number> = {};

  const toast = useToastStore();

  const get = (wc: string, file: string): FileState | null => files[keyOf(wc, file)] ?? null;

  // ---- loading ----
  const inflight = new Map<string, Promise<FileState>>();
  /** Read the detail once; `force` reads again and drops what was chosen. */
  function load(wc: string, file: string, force = false): Promise<FileState> {
    const key = keyOf(wc, file);
    const existing = inflight.get(key);
    if (existing) return existing;
    const have = files[key];
    if (have && have.phase === "ready" && !force) return Promise.resolve(have);
    const p = read(wc, file).finally(() => inflight.delete(key));
    inflight.set(key, p);
    return p;
  }
  async function read(wc: string, file: string): Promise<FileState> {
    const key = keyOf(wc, file);
    if (!files[key]) files[key] = blankState();
    else Object.assign(files[key], blankState());
    const st = files[key];
    try {
      const d = await svnConflictDetail(wc, file);
      st.detail = d;
      st.sel = d.blocks.map(() => ({ mode: "pending", text: "", baseOpen: false }));
      st.props = Object.fromEntries(d.props.map((p) => [p.name, { pick: null, value: p.mine ?? "" }]));
      st.phase = "ready";
      void loadServer(wc, file, d.right_revision);
    } catch (e) {
      st.error = toCommandError(e);
      st.phase = "error";
    }
    return st;
  }

  /** The author and message of the server revision (svn log; no author when it fails). */
  async function loadServer(wc: string, file: string, revision: number | null) {
    const key = `${keyOf(wc, file)}\u0000${revision ?? ""}`;
    if (revision == null || key in servers) return;
    servers[key] = null;
    try {
      const list: SvnLogEntry[] = await runWithAuth((c) =>
        svnLog(wc, { limit: 1, before: revision + 1, target: file }, c),
      );
      const e = list[0];
      if (e) servers[key] = { revision: e.revision, author: e.author ?? "", message: e.message ?? "", date: e.date ?? "" };
    } catch {
      /* no author shown */
    }
  }
  const serverOf = (wc: string, file: string, revision: number | null | undefined): ServerInfo | null =>
    revision == null ? null : servers[`${keyOf(wc, file)}\u0000${revision}`] ?? null;

  let running = 0;
  const queue: (() => Promise<void>)[] = [];
  function pump() {
    while (running < 2 && queue.length) {
      const job = queue.shift()!;
      running++;
      void job().finally(() => {
        running--;
        pump();
      });
    }
  }
  /** Read the details of conflicted files in the background so the list can show "文本 1 / 2". */
  function prefetch(wc: string, list: string[]) {
    for (const f of list.slice(0, 40)) {
      if (files[keyOf(wc, f)]) continue;
      queue.push(async () => {
        await load(wc, f);
      });
    }
    pump();
  }

  /** Forget files that are no longer conflicted. */
  function prune(wc: string, conflicted: string[]) {
    const keep = new Set(conflicted.map((f) => keyOf(wc, f)));
    for (const k of Object.keys(files)) if (k.startsWith(`${wc}\u0000`) && !keep.has(k)) delete files[k];
  }

  // ---- blocks ----
  const chosenCount = (st: FileState | null) => (st ? st.sel.filter((s) => s.mode !== "pending").length : 0);
  const allChosen = (st: FileState | null) => !!st && st.sel.length > 0 && chosenCount(st) === st.sel.length && !st.editing;

  function choose(st: FileState, index: number, mode: Exclude<BlockMode, "pending" | "manual">) {
    if (st.save === "saving" || st.editing) return;
    st.sel[index].mode = mode;
    st.sel[index].text = "";
    st.current = nextPending(st, index) ?? index;
    afterEdit(st);
  }
  function nextPending(st: FileState, from: number): number | null {
    for (let k = 1; k <= st.sel.length; k++) {
      const i = (from + k) % st.sel.length;
      if (st.sel[i].mode === "pending") return i;
    }
    return null;
  }
  function reselect(st: FileState, index: number) {
    if (st.save === "saving" || st.editing) return;
    st.sel[index].mode = "pending";
    st.sel[index].text = "";
    st.current = index;
    afterEdit(st);
  }
  function resetAll(st: FileState) {
    if (st.save === "saving" || st.editing) return;
    for (const s of st.sel) {
      s.mode = "pending";
      s.text = "";
    }
    st.current = 0;
    afterEdit(st);
  }
  function fillAll(st: FileState, mode: "mine" | "theirs") {
    if (st.save === "saving") return;
    st.editing = null;
    for (const s of st.sel) {
      s.mode = mode;
      s.text = "";
    }
    afterEdit(st);
  }
  function afterEdit(st: FileState) {
    st.fx = true;
    if (st.save === "failed") {
      st.save = "idle";
    }
  }
  /** Move the current block up or down (up / down buttons, J / K). */
  function goBlock(st: FileState, delta: number) {
    if (st.editing || st.sel.length < 2) return;
    st.current = Math.max(0, Math.min(st.sel.length - 1, st.current + delta));
  }
  function toggleBase(st: FileState, index: number) {
    st.sel[index].baseOpen = !st.sel[index].baseOpen;
  }

  // ---- manual edit ----
  function beginEdit(st: FileState, index: number) {
    if (st.save === "saving" || st.editing) return;
    const b = st.detail!.blocks[index];
    const sel = st.sel[index];
    const text =
      sel.mode === "manual"
        ? sel.text
        : sel.mode === "pending"
          ? b.mine.join("\n")
          : (sel.mode === "theirs" ? b.theirs : sel.mode === "both" ? [...b.mine, ...b.theirs] : b.mine).join("\n");
    st.fx = true;
    st.editing = { index, text, prev: { ...sel } };
    st.current = index;
  }
  function fillEdit(st: FileState, from: "mine" | "theirs") {
    if (!st.editing) return;
    const b = st.detail!.blocks[st.editing.index];
    st.editing.text = (from === "mine" ? b.mine : b.theirs).join("\n");
  }
  function finishEdit(st: FileState) {
    if (!st.editing) return;
    const { index, text } = st.editing;
    st.sel[index].mode = "manual";
    st.sel[index].text = text;
    st.editing = null;
    st.current = nextPending(st, index) ?? index;
    afterEdit(st);
  }
  function cancelEdit(st: FileState) {
    if (!st.editing) return;
    st.fx = true;
    st.sel[st.editing.index] = { ...st.editing.prev };
    st.editing = null;
  }

  // ---- saving ----
  async function run(
    wc: string,
    file: string,
    st: FileState,
    job: () => Promise<{ trashed?: boolean; snapshot_id?: string | null } | void>,
    tag: string,
    undoTitle?: LiveText,
  ) {
    st.save = "saving";
    st.saveError = "";
    st.snapFail = "";
    st.stale = false;
    try {
      const r = await job();
      await afterResolved(wc, file, tag);
      // 处理前的版本存了快照：状态舱进入撤销形态；没有快照时才提示「移到回收站」
      const offered = !!(r && undoTitle && useTmStore().offerUndo(wc, r.snapshot_id, undoTitle));
      if (r && r.trashed && !offered) toast.success(() => plat(t("你的版本已移到回收站")));
      return true;
    } catch (e) {
      const err = toCommandError(e);
      if (err.kind === "snapshot_failed") {
        st.save = "idle";
        st.snapFail = err.message;
        return false;
      }
      st.save = "failed";
      st.saveError = err.message;
      st.stale = err.kind === "stale_diff";
      return false;
    }
  }

  const nameOf = (file: string) => file.slice(file.lastIndexOf("/") + 1) || file;

  function saveBlocks(wc: string, file: string, skip = false) {
    const st = get(wc, file);
    if (!st?.detail || !allChosen(st) || st.save === "saving") return Promise.resolve(false);
    const choices: BlockChoice[] = st.sel.map((s, i) => ({
      index: st.detail!.blocks[i].index,
      choice: s.mode as BlockChoice["choice"],
      ...(s.mode === "manual" ? { text: s.text } : {}),
    }));
    return run(wc, file, st, () => svnResolveBlocks(wc, file, st.detail!.fingerprint, choices, skip), t("已解决"), () => t("已保存 {name} 并标记已解决", { name: nameOf(file) }));
  }

  function resolveWhole(wc: string, file: string, accept: ResolveAccept, skip = false) {
    const st = get(wc, file);
    if (!st || st.save === "saving") return Promise.resolve(false);
    const title: LiveText | undefined =
      accept === "theirs-full" ? () => t("已用服务器的版本覆盖 {name}", { name: nameOf(file) }) : accept === "mine-full" ? () => t("已用我的版本覆盖 {name}", { name: nameOf(file) }) : accept === "base" ? () => t("已把 {name} 回到基础版本", { name: nameOf(file) }) : undefined;
    return run(wc, file, st, () => svnResolve(wc, [file], accept, skip), t("已解决"), title);
  }

  function saveProps(wc: string, file: string) {
    const st = get(wc, file);
    if (!st?.detail || st.save === "saving") return Promise.resolve(false);
    const picks = Object.entries(st.props);
    if (picks.some(([, p]) => p.pick == null)) return Promise.resolve(false);
    return run(
      wc,
      file,
      st,
      async () => {
        for (const [name, p] of picks) await svnResolveProp(wc, file, name, p.value);
      },
      t("属性已解决"),
    );
  }

  function saveTree(wc: string, file: string, skip = false) {
    const st = get(wc, file);
    if (!st || !st.treeChoice || st.save === "saving") return Promise.resolve(false);
    const choice = st.treeChoice;
    return run(wc, file, st, () => svnResolveTree(wc, file, choice, skip), t("已解决"), choice === "accept_delete" ? () => t("已接受服务器的删除，{name} 已移除", { name: nameOf(file) }) : undefined);
  }

  function saveBinary(wc: string, file: string, skip = false) {
    const st = get(wc, file);
    if (!st || !st.binChoice) return Promise.resolve(false);
    return resolveWhole(wc, file, st.binChoice === "mine" ? "mine-full" : "theirs-full", skip);
  }

  /** Reload the status, mark the file, and move on to the next conflict (or finish). */
  async function afterResolved(wc: string, file: string, tag: string) {
    delete files[keyOf(wc, file)];
    resolvedTags[keyOf(wc, file)] = tag;
    settling[keyOf(wc, file)] = true;
    const store = useWcStore();
    const view = useWsViewStore();
    try {
      await store.refresh(wc);
    } finally {
      delete settling[keyOf(wc, file)];
    }
    const conflicts = (store.snap(wc)?.items ?? []).filter((s) => categoryOf(s) === "conflict").map((s) => s.path);
    if (conflicts.length === 0) {
      done.value = { path: wc, total: Math.max(baseline[wc] ?? 1, 1) };
      delete baseline[wc];
      if (view.filter === "conflict") view.filter = "all";
      return;
    }
    const idx = conflicts.findIndex((p) => p > file);
    const next = conflicts[idx >= 0 ? idx : 0];
    view.selected = [next];
    view.focus = next;
    view.anchor = next;
  }

  /** Keeps `baseline` and drops the banner when new conflicts appear. Called with every status. */
  function observe(wc: string, conflicted: string[]) {
    if (conflicted.length > (baseline[wc] ?? 0)) baseline[wc] = conflicted.length;
    if (conflicted.length === 0 && !done.value) delete baseline[wc];
    if (conflicted.length > 0 && done.value?.path === wc) done.value = null;
    prune(wc, conflicted);
  }
  function closeDone() {
    done.value = null;
  }
  function clearTags(wc: string) {
    for (const k of Object.keys(resolvedTags)) if (k.startsWith(`${wc}\u0000`)) delete resolvedTags[k];
    delete baseline[wc];
  }

  // ---- unsaved work ----
  /** Files of the working copy with choices that are not saved yet. */
  function unsavedOf(wc: string): string[] {
    const out: string[] = [];
    for (const [k, st] of Object.entries(files)) {
      if (!k.startsWith(`${wc}\u0000`)) continue;
      const touched = st.sel.some((s) => s.mode !== "pending") || Object.values(st.props).some((p) => p.pick != null);
      if (touched) out.push(k.slice(wc.length + 1));
    }
    return out;
  }
  function discard(wc: string) {
    for (const k of Object.keys(files)) if (k.startsWith(`${wc}\u0000`)) delete files[k];
  }

  return {
    files,
    resolvedTags,
    settling,
    done,
    get,
    load,
    prefetch,
    serverOf,
    observe,
    closeDone,
    clearTags,
    chosenCount,
    allChosen,
    choose,
    reselect,
    resetAll,
    fillAll,
    toggleBase,
    goBlock,
    beginEdit,
    fillEdit,
    finishEdit,
    cancelEdit,
    saveBlocks,
    resolveWhole,
    afterResolved,
    saveProps,
    saveTree,
    saveBinary,
    unsavedOf,
    discard,
    saving,
  };
});
