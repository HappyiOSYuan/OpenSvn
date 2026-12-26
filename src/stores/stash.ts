import { defineStore } from "pinia";
import { computed, nextTick, reactive, ref, watch } from "vue";
import { stashApply, stashDelete, stashDetail, stashList, stashPreview, stashSave, svnCancel, toCommandError } from "../api/svn";
import type { DiffFile, RestoreChoice, StashDetail, StashFile, StashSummary, SvnStatus } from "../api/types";
import { captureRows, flyChips } from "../components/stash/fly";
import { hm, nowTs, whenLabel } from "../components/timemachine/tmUtil";
import { categoryOf } from "../utils/wc";
import { useClStore } from "./changelist";
import { usePodStore } from "./pod";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";
import { monthDay } from "../i18n";

export type StashStep = "list" | "confirm" | "result";
export type StashScope = "all" | "sel" | "group";

export interface StashDialog {
  open: boolean;
  scope: StashScope;
  ids: string[];
  gid: string | null;
  untracked: boolean;
  name: string;
  /** 名称被用户改过：换范围时不再自动换默认名。 */
  touched: boolean;
  /** 存储失败的原文；空 = 没有失败。 */
  fail: string;
  busy: boolean;
}

/** 取回没有一次做完时，抽屉结果步骤里显示的内容。 */
export interface StashResult {
  stashId: string;
  title: string;
  desc: string;
  raw: string[];
  rawLabel: string;
  files: { path: string; ok: boolean; text: string }[];
  retry: string[];
}

const LOCK_RE = /E155004|locked/i;
const POD_RUN = "st-run";
const POD_VIEW = "st-view";
const rm = () => document.documentElement.classList.contains("rm");
const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));
const baseName = (p: string) => p.slice(p.lastIndexOf("/") + 1) || p;

/** 默认名：「12月19日 15:42」 */
export function defaultName(): string {
  const d = new Date(nowTs());
  return `${monthDay(d)} ${hm(d.getTime())}`;
}

/** 贮藏（handoff 2.4 – 2.6）：列表、预览、对话框、取回与冲撞、删除。快照和贮藏共用同一个抽屉（时光机 store 管抽屉开关）。 */
export const useStashStore = defineStore("stash", () => {
  const tm = useTmStore();
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const pod = usePodStore();
  const cl = useClStore();
  const wsView = useWsViewStore();

  const path = computed(() => ws.currentPath ?? "");
  const list = ref<StashSummary[]>([]);
  const phase = ref<"idle" | "loading" | "ready" | "error">("idle");
  const loadError = ref("");
  const count = computed(() => list.value.length);
  const bytes = computed(() => list.value.reduce((n, s) => n + s.bytes, 0));

  // ---- 抽屉里的状态 ----
  const step = ref<StashStep>("list");
  const expanded = ref<string | null>(null);
  const details = reactive<Record<string, StashDetail>>({});
  const pvFile = ref<string | null>(null);
  const pvMode = ref<"then" | "current">("then");
  const pv = reactive({ loading: false, diff: null as DiffFile | null, error: "" });
  let pvToken = 0;

  const choices = reactive<Record<string, RestoreChoice>>({});
  /** 取回后删除这条贮藏（点「取回并删除贮藏」时预先勾上，可改）。 */
  const drop = ref(true);
  const busy = ref<"" | "apply">("");
  const result = ref<StashResult | null>(null);

  const dialog = reactive<StashDialog>({ open: false, scope: "all", ids: [], gid: null, untracked: false, name: "", touched: false, fail: "", busy: false });
  const deleting = ref<StashSummary | null>(null);
  const deleteBusy = ref(false);

  const current = computed(() => list.value.find((s) => s.id === expanded.value) ?? null);
  const detail = computed(() => (expanded.value ? details[expanded.value] ?? null : null));
  const pvEntry = computed<StashFile | null>(() => detail.value?.files.find((f) => f.path === pvFile.value) ?? null);
  const collided = computed(() => detail.value?.files.filter((f) => f.collides) ?? []);
  const direct = computed(() => detail.value?.files.filter((f) => !f.collides) ?? []);
  /** 确认按钮上的数字：能直接写回的 + 选了覆盖的。 */
  const applyCount = computed(() => direct.value.length + collided.value.filter((f) => choices[f.path] === "overwrite").length);
  /** 主画布是否换成贮藏预览（不褪色）。 */
  const previewing = computed(() => tm.open && tm.tab === "stash" && (step.value === "list" || step.value === "confirm") && !!expanded.value && !!pvFile.value && busy.value === "");

  // ---- 读取 ----
  async function reload(opts: { quiet?: boolean } = {}) {
    const p = path.value;
    if (!p) {
      list.value = [];
      return;
    }
    if (!opts.quiet && !list.value.length) phase.value = "loading";
    try {
      const l = await stashList(p);
      if (path.value !== p) return;
      list.value = l;
      phase.value = "ready";
      loadError.value = "";
      if (expanded.value && !l.some((s) => s.id === expanded.value)) collapse();
    } catch (e) {
      if (path.value !== p) return;
      phase.value = "error";
      loadError.value = toCommandError(e).message;
    }
  }
  watch(
    path,
    () => {
      list.value = [];
      phase.value = "idle";
      resetDrawer();
      void reload({ quiet: true });
    },
    { immediate: true },
  );
  async function fetchDetail(id: string): Promise<StashDetail | null> {
    const p = path.value;
    if (!p) return null;
    try {
      const d = await stashDetail(p, id);
      details[id] = d;
      return d;
    } catch (e) {
      pod.result({ tone: "err", title: () => t("读取贮藏失败"), sub: toCommandError(e).message, wcPath: null });
      return null;
    }
  }

  // ---- 打开 / 切换分段 ----
  function resetDrawer() {
    collapse();
    step.value = "list";
    result.value = null;
    busy.value = "";
  }
  watch(
    () => tm.open,
    (o) => {
      if (!o) resetDrawer();
    },
  );
  watch(
    () => tm.tab,
    (item) => {
      if (item !== "stash") resetDrawer();
    },
  );

  /** 打开抽屉到某个分段（已打开就切换）；可同时展开一条贮藏。 */
  async function openTab(item: "tm" | "stash", stashId?: string) {
    if (tm.open && tm.tab === item) {
      if (item === "stash") {
        await reload({ quiet: true });
        if (stashId) await expand(stashId, true);
      }
      return;
    }
    if (tm.open && tm.busy) return;
    if (tm.open) {
      tm.dir = item === "stash" ? "fwd" : "back";
      tm.collapse();
      tm.step = "list";
      tm.result = null;
      resetDrawer();
      tm.tab = item;
      if (item === "tm") void tm.reload({ quiet: true });
    } else {
      await tm.openDrawer({ tab: item });
    }
    if (item === "stash") {
      await reload({ quiet: true });
      if (stashId) await expand(stashId, true);
    }
  }
  function toggleTab(item: "tm" | "stash") {
    if (tm.open && tm.tab === item) tm.close();
    else void openTab(item);
  }

  // ---- 展开 / 预览 ----
  function collapse() {
    expanded.value = null;
    pvFile.value = null;
    pv.diff = null;
    pv.error = "";
    pvToken++;
  }
  async function expand(id: string, force = false) {
    if (expanded.value === id && !force) {
      collapse();
      return;
    }
    expanded.value = id;
    pvFile.value = null;
    pv.diff = null;
    const d = await fetchDetail(id);
    if (!d || expanded.value !== id) return;
    const first = d.files.find((f) => f.node === "file") ?? d.files[0];
    if (first) selectFile(first.path);
  }
  function selectFile(file: string) {
    pvFile.value = file;
    pvMode.value = "then";
    void loadPreview();
  }
  function exitPreview() {
    pvFile.value = null;
    pvToken++;
  }
  async function loadPreview() {
    const p = path.value;
    const id = expanded.value;
    const file = pvFile.value;
    if (!p || !id || !file) return;
    const seq = ++pvToken;
    pv.error = "";
    pv.loading = true;
    try {
      const d = await stashPreview(p, id, file, pvMode.value);
      if (seq !== pvToken) return;
      pv.diff = d;
    } catch (e) {
      if (seq !== pvToken) return;
      pv.diff = null;
      pv.error = toCommandError(e).message;
    } finally {
      if (seq === pvToken) pv.loading = false;
    }
  }
  function reloadPreview() {
    void loadPreview();
  }
  // 状态舱：正在看贮藏（预览，窗口不褪色）
  watch(
    () => (previewing.value && current.value ? current.value : null),
    (s) => {
      if (s) pod.view({ id: POD_VIEW, wcPath: null, title: () => t("正在看贮藏「{name}」", { name: s.name }), sub: () => t("工作副本没有变化") });
      else pod.clear(POD_VIEW);
    },
    { immediate: true },
  );

  // ---- 贮藏对话框 ----
  /** 这个范围里的改动：能贮藏的、和不会贮藏的原因。 */
  function classify(scope: StashScope, ids: string[], gid: string | null, untracked: boolean) {
    const items: SvnStatus[] = (wc.snap(path.value)?.items ?? []).filter((s) => categoryOf(s) !== null);
    const cand = scope === "group" ? items.filter((s) => s.changelist === gid) : scope === "sel" ? items.filter((s) => ids.includes(s.path)) : items;
    const take: SvnStatus[] = [];
    let conf = 0;
    let dirs = 0;
    let miss = 0;
    let unt = 0;
    for (const s of cand) {
      const cat = categoryOf(s);
      if (cat === "conflict") conf++;
      else if (cat === "missing") miss++;
      else if (cat === "untracked") {
        unt++;
        if (untracked && scope !== "group") take.push(s);
      } else if (cl.whyNot(s.path) === "directory" || (s.status_code || s.status) === "normal") dirs++;
      else take.push(s);
    }
    return { take, conf, dirs, miss, unt };
  }
  const dialogScope = computed(() => classify(dialog.scope, dialog.ids, dialog.gid, dialog.untracked));
  /** 每个分组里能贮藏的文件数（分组下拉里写）。 */
  const groupTakeCount = (name: string) => classify("group", [], name, false).take.length;
  const canStashAny = computed(() => classify("all", [], null, false).take.length > 0);

  function openDialog(o: { scope?: StashScope; ids?: string[]; gid?: string | null; untracked?: boolean } = {}) {
    if (!path.value || dialog.open) return;
    const scope = o.scope ?? "all";
    const gid = scope === "group" ? o.gid ?? cl.names[0] ?? null : null;
    const ids = o.ids ?? [];
    const untracked = o.untracked ?? (scope === "sel" && ids.some((i) => categoryOf((wc.snap(path.value)?.items ?? []).find((s) => s.path === i) ?? ({} as SvnStatus)) === "untracked"));
    Object.assign(dialog, { open: true, scope, ids, gid, untracked, name: gid ?? defaultName(), touched: false, fail: "", busy: false });
  }
  function setScope(scope: StashScope) {
    dialog.scope = scope;
    if (scope === "group") dialog.gid = dialog.gid ?? cl.names[0] ?? null;
    if (!dialog.touched) dialog.name = scope === "group" && dialog.gid ? dialog.gid : defaultName();
    dialog.fail = "";
  }
  function setGroup(name: string) {
    dialog.gid = name;
    if (!dialog.touched) dialog.name = name;
  }
  function closeDialog() {
    if (dialog.busy) return;
    dialog.open = false;
  }

  async function save() {
    const p = path.value;
    if (!p || dialog.busy) return;
    const { take } = dialogScope.value;
    const files = take.map((s) => s.path);
    if (!files.length) return;
    dialog.busy = true;
    dialog.fail = "";
    const chips = captureRows(files);
    let r;
    try {
      r = await stashSave(p, dialog.name.trim(), files, dialog.untracked && dialog.scope !== "group");
    } catch (e) {
      dialog.busy = false;
      dialog.fail = toCommandError(e).message;
      return;
    }
    dialog.busy = false;
    dialog.open = false;
    const skipped = new Set(r.skipped.map((s) => s.path));
    const done = files.filter((f) => !skipped.has(f));
    wsView.leaving = new Set(done);
    const btn = document.getElementById("st-btn");
    const fly = flyChips(chips, btn);
    await sleep(rm() ? 0 : 230);
    await wc.refresh(p, { quiet: true });
    wsView.leaving = new Set();
    wsView.stamp++;
    await Promise.all([reload({ quiet: true }), cl.load(p)]);
    await fly;
    pod.undo({
      wcPath: p,
      title: () => t("已贮藏 {stashed} 个文件「{name}」", { stashed: r.stashed, name: r.name }),
      sub: () => t("挪开了，在顶栏「贮藏」里拿回来"),
      label: () => t("撤销"),
      viewLabel: () => t("查看贮藏"),
      onUndo: () => void undoSave(r.id, done, r.name),
      onView: () => void openTab("stash", r.id),
    });
  }

  /** 撤销贮藏 = 取回并删除这条。 */
  async function undoSave(id: string, paths: string[], name: string) {
    const p = path.value;
    try {
      const r = await stashApply(p, id, [], {}, true);
      const done = r.files.filter((f) => f.status === "restored").map((f) => f.path);
      tm.mark(done.map((f) => ({ path: f, label: t("已取回") })));
      await wc.refresh(p, { quiet: true });
      wsView.stamp++;
      await Promise.all([reload({ quiet: true }), cl.load(p)]);
      await nextTick();
      void flyChips(captureRows(done.length ? done : paths), document.getElementById("st-btn"), true);
      pod.result({ wcPath: p, tone: "ok", title: () => t("已撤销贮藏，{restored} 个文件的改动已写回", { restored: r.restored }), sub: r.failed ? t("{failed} 个文件没有写回，它们还在贮藏「{name}」里", { failed: r.failed, name }) : undefined });
    } catch (e) {
      pod.result({ wcPath: p, tone: "err", persistent: true, title: () => t("撤销贮藏没有完成"), sub: toCommandError(e).message });
    }
  }

  // ---- 取回 ----
  /** 点「取回并保留 / 取回并删除」：没有冲撞直接取回，有就换到确认步骤。 */
  async function getBack(id: string, keep: boolean) {
    if (busy.value) return;
    const d = await fetchDetail(id);
    if (!d) return;
    expanded.value = id;
    drop.value = !keep;
    for (const k of Object.keys(choices)) delete choices[k];
    const hit = d.files.filter((f) => f.collides);
    if (!hit.length) {
      await runApply();
      return;
    }
    for (const f of hit) choices[f.path] = "keep";
    tm.dir = "fwd";
    step.value = "confirm";
    focusCollide(hit[0].path);
  }
  function focusCollide(file: string) {
    pvFile.value = file;
    pvMode.value = "current";
    void loadPreview();
  }
  function back() {
    if (busy.value) return;
    tm.dir = "back";
    step.value = "list";
    result.value = null;
    if (detail.value) {
      const first = detail.value.files.find((f) => f.node === "file") ?? detail.value.files[0];
      if (first) selectFile(first.path);
    }
  }

  function rawLines(message: string): string[] {
    return message.split("\n").map((l) => l.trim()).filter(Boolean);
  }

  async function runApply(only?: string[]) {
    const p = path.value;
    const d = detail.value;
    if (!p || !d || busy.value) return;
    const files = (only ?? d.files.map((f) => f.path)).filter((f) => d.files.some((x) => x.path === f));
    const ch: Record<string, RestoreChoice> = {};
    for (const f of d.files) if (f.collides && files.includes(f.path)) ch[f.path] = choices[f.path] ?? "keep";
    busy.value = "apply";
    pod.task({
      id: POD_RUN,
      wcPath: p,
      title: () => t("正在取回「{name}」", { name: d.name }),
      sideText: () => t("正在取回…"),
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("stash").catch(() => undefined) }],
    });
    let r;
    try {
      r = await stashApply(p, d.id, files, ch, drop.value);
    } catch (e) {
      busy.value = "";
      pod.clear(POD_RUN);
      const err = toCommandError(e);
      if (err.kind === "cancelled") return;
      showResult({
        stashId: d.id,
        title: t("取回没有完成"),
        desc: LOCK_RE.test(err.message) ? t("svn 报告工作副本被锁定，没有写回任何文件，工作区保持原样。贮藏还在，可以稍后重试。") : t("没有写回任何文件，工作区保持原样。贮藏还在，可以稍后重试。"),
        raw: rawLines(err.message),
        rawLabel: LOCK_RE.test(err.message) ? t("svn 原始报错") : t("原始报错"),
        files: [],
        retry: files,
      });
      return;
    }
    busy.value = "";
    pod.clear(POD_RUN);
    const done = r.files.filter((f) => f.status === "restored");
    const failed = r.files.filter((f) => f.status === "failed");
    const kept = r.files.filter((f) => f.status === "kept");
    const name = d.name;
    if (done.length) {
      tm.mark(done.map((f) => ({ path: f.path, label: t("已取回") })));
    }
    await wc.refresh(p, { quiet: true });
    wsView.stamp++;
    await Promise.all([reload({ quiet: true }), cl.load(p)]);
    if (r.cancelled) {
      pod.result({ wcPath: p, tone: "warn", title: () => t("已取消取回，写回了 {n} 个文件", { n: done.length }), sub: failed.length ? () => t("{n} 个没有完成", { n: failed.length }) : undefined });
      return;
    }
    if (failed.length) {
      const msgs = failed.map((f) => f.message ?? "").filter(Boolean);
      const all = done.length === 0;
      showResult({
        stashId: d.id,
        title: all ? t("取回没有完成") : t("取回了 {n} 个文件，{n2} 个没有完成", { n: done.length, n2: failed.length }),
        desc: all
          ? msgs.some((m) => LOCK_RE.test(m)) ? t("svn 报告工作副本被锁定，没有写回任何文件，工作区保持原样。贮藏还在，可以稍后重试。") : t("没有写回任何文件，工作区保持原样。贮藏还在，可以稍后重试。")
          : t("没完成的文件保持原样，它们还在贮藏里，可以单独重试。"),
        raw: msgs.flatMap(rawLines),
        rawLabel: msgs.some((m) => LOCK_RE.test(m) || /^svn:/m.test(m)) ? t("svn 原始报错") : t("原始报错"),
        files: all ? [] : r.files.filter((f) => f.status !== "kept").map((f) => ({ path: f.path, ok: f.status === "restored", text: f.status === "restored" ? t("已写回") : t("写回失败") })),
        retry: failed.map((f) => f.path),
      });
      return;
    }
    tm.close();
    await nextTick();
    void flyChips(captureRows(done.map((f) => f.path)), document.getElementById("st-btn"), true);
    const wasDrop = drop.value;
    const keptCount = kept.length;
    const firstKept = kept.length ? baseName(kept[0].path) : "";
    const wasDropped = r.dropped;
    const keptName = () => keptCount > 1 ? t("{name} 等 {n} 个文件", { name: firstKept, n: keptCount }) : firstKept;
    const sub = () => keptCount
      ? (wasDrop ? t("保留了 {name} 的当前内容，贮藏里留着它", { name: keptName() }) : t("保留了 {name} 的当前内容", { name: keptName() }))
      : r.new_snapshot_id ? t("覆盖前的内容已另存快照") : wasDropped ? t("贮藏已删除") : t("贮藏仍保留");
    const snapId = r.new_snapshot_id;
    pod.result({
      wcPath: p,
      tone: "ok",
      ttl: 5000,
      title: () => t("已取回 {n} 个文件「{name}」", { n: done.length, name }),
      sub,
      buttons: [snapId ? { label: () => t("在时光机里看"), kind: "link", run: () => void tm.openDrawer({ snapId }) } : { label: () => t("查看贮藏"), kind: "link", run: () => void openTab("stash") }],
    });
  }

  function showResult(r: StashResult) {
    result.value = r;
    tm.dir = "fwd";
    step.value = "result";
    if (!tm.open) void openTab("stash", r.stashId);
  }
  function retryResult() {
    const r = result.value;
    if (!r) return;
    result.value = null;
    step.value = "confirm";
    void runApply(r.retry);
  }
  function dismissResult() {
    result.value = null;
    tm.close();
  }

  // ---- 删除一条贮藏 ----
  function askDelete(s: StashSummary) {
    deleting.value = s;
  }
  async function confirmDelete() {
    const s = deleting.value;
    const p = path.value;
    if (!s || !p) return;
    deleteBusy.value = true;
    try {
      await stashDelete(p, s.id);
      deleting.value = null;
      if (expanded.value === s.id) collapse();
      list.value = list.value.filter((x) => x.id !== s.id);
      pod.result({ wcPath: p, tone: "ok", title: () => t("已删除贮藏「{name}」", { name: s.name }) });
      await Promise.all([reload({ quiet: true }), tm.refreshUsage()]);
    } catch (e) {
      deleting.value = null;
      pod.result({ wcPath: p, tone: "err", title: () => t("删除贮藏失败"), sub: toCommandError(e).message });
    } finally {
      deleteBusy.value = false;
    }
  }

  /** 分组里文件已贮藏的提示：这个分组现在没有文件、又有贮藏带着它。 */
  function stashedGroup(name: string): { id: string; n: number; when: string } | null {
    const s = list.value.find((x) => x.groups.includes(name));
    return s ? { id: s.id, n: s.files_count, when: whenLabel(s.created_at) } : null;
  }

  return {
    list,
    phase,
    loadError,
    count,
    bytes,
    step,
    expanded,
    details,
    pvFile,
    pvMode,
    pv,
    choices,
    drop,
    busy,
    result,
    dialog,
    deleting,
    deleteBusy,
    current,
    detail,
    pvEntry,
    collided,
    direct,
    applyCount,
    previewing,
    dialogScope,
    canStashAny,
    groupTakeCount,
    reload,
    openTab,
    toggleTab,
    collapse,
    expand,
    selectFile,
    exitPreview,
    reloadPreview,
    focusCollide,
    openDialog,
    setScope,
    setGroup,
    closeDialog,
    save,
    getBack,
    back,
    runApply,
    retryResult,
    dismissResult,
    askDelete,
    confirmDelete,
    stashedGroup,
  };
});
