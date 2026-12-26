import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import {
  onSvnProgress,
  settingsGet,
  settingsSet,
  snapshotClearAll,
  snapshotDelete,
  snapshotDetail,
  snapshotList,
  snapshotPreview,
  snapshotRestore,
  snapshotUndoUpdate,
  snapshotUsage,
  svnCancel,
  toCommandError,
} from "../api/svn";
import type {
  AppSettings,
  DiffFile,
  RestoreChoice,
  RestoreFileResult,
  SnapshotDetail,
  SnapshotFile,
  SnapshotPreviewMode,
  SnapshotSummary,
  SnapshotUsage,
  UpdateResult,
} from "../api/types";
import { dayLabel, hm, isToday, restoredTag, verbOf } from "../components/timemachine/tmUtil";
import { usePodStore } from "./pod";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { useWsViewStore } from "./wsView";
import { t, type LiveText } from "../i18n";

export type TmStep = "list" | "confirm" | "undo" | "result";

/** 恢复 / 撤销更新没有一次做完时，抽屉结果步骤里显示的内容。 */
export interface TmResult {
  kind: "fail" | "partial" | "undofail" | "undopartial";
  snapId: string;
  title: string;
  desc: string;
  /** svn 或文件系统的原始报错，一行一条。 */
  raw: string[];
  rawLabel: string;
  /** 逐个文件的结果（部分失败）。 */
  files: { path: string; ok: boolean; text: string }[];
  /** 文件被占用的提示。 */
  busyHint: boolean;
  /** 重试要处理的文件。 */
  retry: string[];
}

const NET_RE = /E170013|E731001|E670002|E670003|E670008|Unable to connect|No such host|timed out|nodename nor servname/i;
const LOCK_RE = /E155004|locked/i;
// i18n-ignore: matches the system's own message
const BUSY_RE = /EBUSY|EPERM|EACCES|being used|正在使用/i;
const POD_PAST = "tm-past";
const POD_RUN = "tm-run";

/** 时光机（tm handoff 4）：抽屉里的快照列表、预览、恢复确认、撤销更新，以及撤销浮条的接线。 */
export const useTmStore = defineStore("timemachine", () => {
  const pod = usePodStore();
  const ws = useWorkspaceStore();
  const wc = useWcStore();

  // ---- 抽屉 ----
  const open = ref(false);
  const step = ref<TmStep>("list");
  /** 抽屉的分段：时光机 / 贮藏（贮藏的内容在 stash store 里）。 */
  const tab = ref<"tm" | "stash">("tm");
  /** 步骤切换方向：向前从右进，返回从左进。 */
  const dir = ref<"fwd" | "back">("fwd");
  const path = ref<string | null>(null);
  const list = ref<SnapshotSummary[]>([]);
  const phase = ref<"idle" | "loading" | "ready" | "error">("idle");
  const loadError = ref("");
  const query = ref("");
  const retentionDays = ref<AppSettings["snapshot_retention_days"]>(14);
  const quotaMb = ref<AppSettings["snapshot_quota_mb"]>(500);
  const usage = ref<SnapshotUsage | null>(null);

  // ---- 展开的快照与预览 ----
  const expanded = ref<string | null>(null);
  const details = reactive<Record<string, SnapshotDetail>>({});
  const checked = reactive<Record<string, string[]>>({});
  const pvFile = ref<string | null>(null);
  const pvMode = ref<SnapshotPreviewMode>("then");
  const pv = reactive({ loading: false, diff: null as DiffFile | null, error: "" });
  let pvToken = 0;

  // ---- 确认 / 进行中 / 结果 ----
  const choices = reactive<Record<string, RestoreChoice>>({});
  const busy = ref<"" | "restore" | "undo">("");
  const result = ref<TmResult | null>(null);
  const deleting = ref<SnapshotSummary | null>(null);
  const deleteBusy = ref(false);
  /** 工作区里刚恢复的行：浅绿 3 秒再褪去。 */
  const marks = ref<Record<string, { label: string; fading: boolean }>>({});

  const current = computed(() => list.value.find((s) => s.id === expanded.value) ?? null);
  const detail = computed(() => (expanded.value ? details[expanded.value] ?? null : null));
  const shown = computed(() => {
    const q = query.value.trim().toLowerCase();
    if (!q) return list.value;
    return list.value.filter((s) => s.paths.some((p) => p.toLowerCase().includes(q)));
  });
  const used = computed(() => list.value.reduce((n, s) => n + s.bytes, 0));
  const usedRatio = computed(() => Math.min(1, used.value / (quotaMb.value * 1024 * 1024)));

  /** 主画布是否换成预览（过去时）。 */
  const previewing = computed(
    () => open.value && (step.value === "list" || step.value === "confirm") && !!expanded.value && !!pvFile.value && busy.value === "",
  );
  const pvSnap = computed(() => current.value);
  const pvEntry = computed<SnapshotFile | null>(() => detail.value?.files.find((f) => f.path === pvFile.value) ?? null);

  watch(open, (o) => (pod.drawerOpen = o), { immediate: true });
  // 过去时：状态舱 + 整个窗口褪色
  watch(
    () => (previewing.value && pvSnap.value ? pvSnap.value : null),
    (s) => {
      if (s) {
        pod.past({ id: POD_PAST, wcPath: null, title: isToday(s.created_at) ? () => t("正在看 {time} {verb}前的样子", { time: hm(s.created_at), verb: verbOf(s) }) : () => t("正在看 {day} {time} {verb}前的样子", { day: dayLabel(s.created_at), time: hm(s.created_at), verb: verbOf(s) }), sub: () => t("工作副本没有变化") });
      } else pod.clear(POD_PAST);
    },
    { immediate: true },
  );
  // 换工作副本：抽屉里的东西都不再属于它
  watch(
    () => ws.currentPath,
    () => {
      close();
      pod.endUndo();
      list.value = [];
      phase.value = "idle";
      path.value = null;
    },
  );

  // ---- 读取 ----
  async function reload(opts: { quiet?: boolean } = {}) {
    const p = ws.currentPath;
    if (!p) return;
    path.value = p;
    if (!opts.quiet) phase.value = "loading";
    try {
      const [l, u] = await Promise.all([snapshotList(p), snapshotUsage().catch(() => null)]);
      if (ws.currentPath !== p) return;
      list.value = l;
      usage.value = u;
      phase.value = "ready";
      loadError.value = "";
      if (expanded.value && !l.some((s) => s.id === expanded.value)) collapse();
    } catch (e) {
      if (ws.currentPath !== p) return;
      phase.value = "error";
      loadError.value = toCommandError(e).message;
    }
  }
  async function loadSettings() {
    try {
      const s = await settingsGet();
      retentionDays.value = s.snapshot_retention_days;
      quotaMb.value = s.snapshot_quota_mb;
    } catch {
      /* keep defaults */
    }
  }
  async function setRetention(v: AppSettings["snapshot_retention_days"]) {
    retentionDays.value = v;
    try {
      const s = await settingsSet({ snapshot_retention_days: v });
      retentionDays.value = s.snapshot_retention_days;
      await refreshUsage();
    } catch (e) {
      pod.result({ tone: "err", title: () => t("没能保存设置"), sub: toCommandError(e).message, wcPath: null });
    }
  }
  async function setQuota(v: AppSettings["snapshot_quota_mb"]) {
    quotaMb.value = v;
    try {
      const s = await settingsSet({ snapshot_quota_mb: v });
      quotaMb.value = s.snapshot_quota_mb;
      await refreshUsage();
    } catch (e) {
      pod.result({ tone: "err", title: () => t("没能保存设置"), sub: toCommandError(e).message, wcPath: null });
    }
  }
  async function refreshUsage() {
    try {
      usage.value = await snapshotUsage();
    } catch {
      /* keep the old number */
    }
    if (open.value) void reload({ quiet: true });
  }

  async function fetchDetail(id: string): Promise<SnapshotDetail | null> {
    const p = ws.currentPath;
    if (!p) return null;
    try {
      const d = await snapshotDetail(p, id);
      details[id] = d;
      return d;
    } catch (e) {
      pod.result({ tone: "err", title: () => t("读取快照失败"), sub: toCommandError(e).message, wcPath: null });
      return null;
    }
  }
  const restorable = (d: SnapshotDetail) => d.files.filter((f) => f.stored).map((f) => f.path);

  // ---- 打开 / 关闭 ----
  async function openDrawer(o: { snapId?: string | null; step?: "confirm" | "undo"; tab?: "tm" | "stash" } = {}) {
    const p = ws.currentPath;
    if (!p) return;
    pod.endUndo();
    if (open.value && tab.value !== (o.tab ?? "tm")) dir.value = o.tab === "stash" ? "fwd" : "back";
    tab.value = o.tab ?? "tm";
    open.value = true;
    step.value = "list";
    dir.value = "fwd";
    result.value = null;
    path.value = p;
    void loadSettings();
    await reload({ quiet: list.value.length > 0 });
    if (o.snapId && list.value.some((s) => s.id === o.snapId)) {
      await expand(o.snapId);
      if (o.step === "confirm") goConfirm();
      else if (o.step === "undo") goUndo();
    } else collapse();
  }
  function close() {
    if (busy.value) return;
    open.value = false;
    step.value = "list";
    collapse();
    result.value = null;
  }
  function toggle() {
    if (open.value) close();
    else void openDrawer();
  }

  // ---- 展开 / 预览 ----
  function collapse() {
    expanded.value = null;
    pvFile.value = null;
    pv.diff = null;
    pv.error = "";
    pvToken++;
  }
  async function expand(id: string) {
    if (expanded.value === id) {
      collapse();
      return;
    }
    expanded.value = id;
    pvFile.value = null;
    pv.diff = null;
    const d = await fetchDetail(id);
    if (!d || expanded.value !== id) return;
    const sum = list.value.find((s) => s.id === id);
    checked[id] = d.files.filter((f) => f.stored).map((f) => f.path);
    if (sum?.undoable) checked[id] = [];
    const first = d.files.find((f) => f.stored) ?? d.files[0];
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
  function setMode(m: SnapshotPreviewMode) {
    pvMode.value = m;
    void loadPreview();
  }
  async function loadPreview() {
    const p = ws.currentPath;
    const id = expanded.value;
    const file = pvFile.value;
    if (!p || !id || !file) return;
    const entry = details[id]?.files.find((f) => f.path === file);
    const seq = ++pvToken;
    pv.error = "";
    if (entry && !entry.stored) {
      pv.diff = null;
      pv.loading = false;
      return;
    }
    pv.loading = true;
    try {
      const d = await snapshotPreview(p, id, file, pvMode.value);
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
  function toggleCheck(id: string, file: string) {
    const cur = checked[id] ?? [];
    checked[id] = cur.includes(file) ? cur.filter((f) => f !== file) : [...cur, file];
  }

  // ---- 恢复确认 ----
  /** 勾选的文件里「后来改过」的。 */
  const laterFiles = computed(() => {
    const d = detail.value;
    if (!d) return [];
    const sel = new Set(checked[d.id] ?? []);
    return d.files.filter((f) => sel.has(f.path) && f.stored && f.changed_later);
  });
  const directFiles = computed(() => {
    const d = detail.value;
    if (!d) return [];
    const sel = new Set(checked[d.id] ?? []);
    return d.files.filter((f) => sel.has(f.path) && f.stored && !f.changed_later);
  });
  /** 确认按钮上的数字：能直接恢复的 + 选了覆盖的。 */
  const restoreCount = computed(() => directFiles.value.length + laterFiles.value.filter((f) => choices[f.path] === "overwrite").length);

  function goConfirm() {
    const d = detail.value;
    if (!d || !(checked[d.id]?.length)) return;
    for (const k of Object.keys(choices)) delete choices[k];
    for (const f of laterFiles.value) choices[f.path] = "keep";
    dir.value = "fwd";
    step.value = "confirm";
    const first = laterFiles.value[0];
    if (first) {
      pvFile.value = first.path;
      pvMode.value = "current";
      void loadPreview();
    }
  }
  function focusCollide(file: string) {
    pvFile.value = file;
    pvMode.value = "current";
    void loadPreview();
  }
  function goUndo() {
    dir.value = "fwd";
    step.value = "undo";
    pvFile.value = null;
    pvToken++;
  }
  function back() {
    if (busy.value) return;
    dir.value = "back";
    step.value = "list";
    result.value = null;
    if (detail.value && !pvFile.value) {
      const first = detail.value.files.find((f) => f.stored) ?? detail.value.files[0];
      if (first) selectFile(first.path);
    } else if (pvMode.value === "current") {
      pvMode.value = "then";
      void loadPreview();
    }
  }

  // ---- 工作区里刚恢复的行 ----
  function mark(files: { path: string; label: string }[]) {
    const next = { ...marks.value };
    for (const f of files) next[f.path] = { label: f.label, fading: false };
    marks.value = next;
    const paths = files.map((f) => f.path);
    window.setTimeout(() => {
      const m = { ...marks.value };
      for (const p of paths) if (m[p]) m[p] = { ...m[p], fading: true };
      marks.value = m;
      window.setTimeout(() => {
        const m2 = { ...marks.value };
        for (const p of paths) if (m2[p]?.fading) delete m2[p];
        marks.value = m2;
      }, 320);
    }, 3000);
  }

  // ---- 恢复 ----
  function rawLines(message: string): string[] {
    return message.split("\n").map((l) => l.trim()).filter(Boolean);
  }
  function fileRows(d: SnapshotDetail, rs: RestoreFileResult[]): TmResult["files"] {
    return rs
      .filter((r) => r.status === "restored" || r.status === "failed")
      .map((r) => {
        const f = d.files.find((x) => x.path === r.path);
        const add = f && (f.restore_action === "write_add" || f.restore_action === "mkdir_add" || d.kind === "tree_conflict");
        return r.status === "restored"
          ? { path: r.path, ok: true, text: add ? t("已写回并重新加入") : t("已写回") }
          : { path: r.path, ok: false, text: add && !/EBUSY|EPERM|ENOENT|EACCES/.test(r.message ?? "") ? t("重新加入失败") : t("写回失败") };
      });
  }

  /** 从快照写回文件。files 是要写的；choices 里 overwrite 的会先把当前内容另存一条快照。 */
  async function runRestore(p: string, d: SnapshotDetail, files: string[], ch: Record<string, RestoreChoice>, quick = false) {
    if (busy.value || !files.length) return;
    busy.value = "restore";
    const when = hm(d.created_at);
    pod.task({
      id: POD_RUN,
      wcPath: p,
      title: () => t("正在恢复 {when} 的快照", { when }),
      sideText: () => t("正在恢复…"),
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("restore").catch(() => undefined) }],
    });
    let r;
    try {
      r = await snapshotRestore(p, d.id, [...files], { ...ch });
    } catch (e) {
      busy.value = "";
      pod.clear(POD_RUN);
      const err = toCommandError(e);
      if (err.kind === "cancelled") return;
      showResult({
        kind: "fail",
        snapId: d.id,
        title: t("恢复没有完成"),
        desc: LOCK_RE.test(err.message) ? t("svn 报告工作副本被锁定，没有写回任何文件，工作区保持原样。快照还在，可以稍后重试。") : t("没有写回任何文件，工作区保持原样。快照还在，可以稍后重试。"),
        raw: rawLines(err.message),
        rawLabel: LOCK_RE.test(err.message) ? t("svn 原始报错") : t("原始报错"),
        files: [],
        busyHint: BUSY_RE.test(err.message),
        retry: files,
      }, quick);
      return;
    }
    busy.value = "";
    pod.clear(POD_RUN);
    const done = r.files.filter((f) => f.status === "restored");
    const failed = r.files.filter((f) => f.status === "failed");
    if (done.length) {
      mark(done.map((f) => ({ path: f.path, label: restoredTag(d.files.find((x) => x.path === f.path) ?? { restore_action: "write" }) })));
    }
    await wc.refresh(p);
    useWsViewStore().stamp++;
    void reload({ quiet: true });
    if (r.cancelled) {
      pod.result({ wcPath: p, tone: "warn", title: () => t("已取消恢复，写回了 {n} 个文件", { n: done.length }), sub: failed.length ? () => t("{n} 个没有完成", { n: failed.length }) : undefined });
      return;
    }
    if (failed.length === 0) {
      if (open.value) close();
      pod.result({
        wcPath: p,
        tone: "ok",
        title: () => t("已恢复 {when} 的 {n} 个文件", { when, n: done.length }),
        sub: r.new_snapshot_id ? () => t("覆盖前的内容已另存快照") : undefined,
        buttons: [{ label: () => t("在时光机里看"), kind: "link", run: () => void openDrawer({ snapId: r.new_snapshot_id ?? d.id }) }],
        ttl: 6000,
      });
      return;
    }
    const msgs = failed.map((f) => f.message ?? "").filter(Boolean);
    const anyBusy = msgs.some((m) => BUSY_RE.test(m));
    const all = done.length === 0;
    showResult({
      kind: all ? "fail" : "partial",
      snapId: d.id,
      title: all ? t("恢复没有完成") : t("恢复了 {n} 个文件，{n2} 个没有完成", { n: done.length, n2: failed.length }),
      desc: all
        ? msgs.some((m) => LOCK_RE.test(m)) ? t("svn 报告工作副本被锁定，没有写回任何文件，工作区保持原样。快照还在，可以稍后重试。") : t("没有写回任何文件，工作区保持原样。快照还在，可以稍后重试。")
        : t("没完成的文件保持原样。快照里仍有它，可以单独重试。"),
      raw: msgs.flatMap(rawLines),
      rawLabel: msgs.some((m) => LOCK_RE.test(m) || /^svn:/m.test(m)) ? t("svn 原始报错") : t("原始报错"),
      files: all ? [] : fileRows(d, r.files),
      busyHint: anyBusy,
      retry: failed.map((f) => f.path),
    }, quick);
  }

  /** 结果：抽屉开着就换到结果步骤；部分失败（以及浮条上撤销失败）状态舱也留一条，不自动消失。 */
  function showResult(r: TmResult, quick: boolean) {
    result.value = r;
    const id = `tm-result:${r.snapId}`;
    if (r.kind === "partial" || r.kind === "undopartial" || quick) {
      pod.result({
        id,
        wcPath: ws.currentPath,
        tone: r.kind === "partial" || r.kind === "undopartial" ? "warn" : "err",
        persistent: true,
        title: r.title,
        buttons: [
          {
            label: () => t("查看"),
            kind: "primary",
            run: () => {
              pod.clear(id);
              void openDrawer({ snapId: r.snapId }).then(() => {
                dir.value = "fwd";
                result.value = r;
                step.value = "result";
              });
            },
          },
        ],
      });
    }
    if (open.value && !quick) {
      dir.value = "fwd";
      step.value = "result";
    }
  }

  async function doRestore() {
    const p = ws.currentPath;
    const d = detail.value;
    if (!p || !d) return;
    const files = [...directFiles.value.map((f) => f.path), ...laterFiles.value.filter((f) => choices[f.path] === "overwrite").map((f) => f.path)];
    const ch: Record<string, RestoreChoice> = {};
    for (const f of files) if (choices[f] === "overwrite") ch[f] = "overwrite";
    await runRestore(p, d, files, ch);
  }
  async function retryResult() {
    const p = ws.currentPath;
    const r = result.value;
    if (!p || !r) return;
    const d = details[r.snapId] ?? (await fetchDetail(r.snapId));
    if (!d) return;
    pod.clear(`tm-result:${r.snapId}`);
    if (r.kind === "undofail" || r.kind === "undopartial") {
      expanded.value = r.snapId;
      await doUndoUpdate();
      return;
    }
    const ch: Record<string, RestoreChoice> = {};
    for (const f of r.retry) if (choices[f] === "overwrite") ch[f] = "overwrite";
    result.value = null;
    await runRestore(p, d, r.retry, ch);
  }
  function dismissResult() {
    const r = result.value;
    if (r) pod.clear(`tm-result:${r.snapId}`);
    close();
  }

  /** 撤销浮条上的「撤销」：全部文件、全部保留当前；有后来改过的文件就交给抽屉确认。 */
  async function quickUndo(p: string, id: string) {
    const d = await fetchDetail(id);
    if (!d) return;
    if (d.files.some((f) => f.stored && f.changed_later)) {
      await openDrawer({ snapId: id, step: "confirm" });
      return;
    }
    await runRestore(p, d, restorable(d), {}, true);
  }

  // ---- 撤销更新 ----
  async function doUndoUpdate() {
    const p = ws.currentPath;
    const id = expanded.value;
    const sum = list.value.find((s) => s.id === id);
    if (!p || !id || !sum || busy.value) return;
    const d = details[id] ?? (await fetchDetail(id));
    if (!d) return;
    const from = sum.update?.from_rev ?? sum.base_rev;
    busy.value = "undo";
    result.value = null;
    const wasOpen = open.value;
    open.value = false;
    pod.task({
      id: POD_RUN,
      wcPath: p,
      title: () => t("正在撤销更新：回到 r{from}", { from }),
      sideText: () => t("正在回到 r{from}", { from }),
      buttons: [{ label: () => t("取消"), kind: "secondary", run: () => void svnCancel("undo_update").catch(() => undefined) }],
    });
    let off: (() => void) | null = null;
    try {
      off = await onSvnProgress((e) => {
        if (e.op === "undo_update") pod.progress(POD_RUN, null, () => t("已处理 {files_done} 个文件", { files_done: e.files_done ?? 0 }));
      });
      const r = await runWithAuth((c) => snapshotUndoUpdate(p, id, c));
      off?.();
      off = null;
      busy.value = "";
      pod.clear(POD_RUN);
      await wc.refresh(p);
      useWsViewStore().stamp++;
      void reload({ quiet: true });
      const failedFiles = r.files.filter((f) => f.status === "failed");
      if (r.cancelled) {
        pod.result({ wcPath: p, tone: "warn", title: () => t("已取消撤销更新"), sub: () => t("工作副本现在在 r{revision}", { revision: r.revision }) });
        return;
      }
      if (failedFiles.length === 0) {
        pod.result({
          wcPath: p,
          tone: "ok",
          title: () => t("已回到 r{revision}，恢复了 {restored} 个文件的本地改动", { revision: r.revision, restored: r.restored }),
          buttons: [{ label: () => t("在时光机里看"), kind: "link", run: () => void openDrawer({ snapId: id }) }],
          ttl: 6000,
        });
        return;
      }
      const msgs = failedFiles.map((f) => f.message ?? "").filter(Boolean);
      await openDrawer({ snapId: id });
      showResult({
        kind: "undopartial",
        snapId: id,
        title: t("已回到 r{revision}，{n} 个文件的本地改动没有写回", { revision: r.revision, n: failedFiles.length }),
        desc: t("没完成的文件保持原样。快照里仍有它，可以单独重试。"),
        raw: msgs.flatMap(rawLines),
        rawLabel: t("原始报错"),
        files: fileRows(d, r.files),
        busyHint: msgs.some((m) => BUSY_RE.test(m)),
        retry: failedFiles.map((f) => f.path),
      }, false);
    } catch (e) {
      off?.();
      busy.value = "";
      pod.clear(POD_RUN);
      const err = toCommandError(e);
      if (err.kind === "cancelled" || err.kind === "auth_required" || err.kind === "cert_untrusted") {
        if (wasOpen) open.value = true;
        return;
      }
      const net = NET_RE.test(err.message);
      const blocked = err.kind === "has_conflicts";
      const rr: TmResult = {
        kind: "undofail",
        snapId: id,
        title: t("撤销更新没有完成"),
        desc: blocked
          ? t("工作副本里还有更早的冲突没解决，解决后才能撤销更新。")
          : net
            ? t("没能连接服务器。工作副本没有变化，仍在 r{revision}，本地改动都在。快照还在，联网后可以重试。", { revision: wc.snap(p)?.revision ?? sum.update?.to_rev ?? "" })
            : t("svn 没能完成回退，部分文件可能已经回到 r{from}，本地改动还没写回。快照还在，可以重试。", { from }),
        raw: rawLines(err.message),
        rawLabel: t("svn 原始报错"),
        files: [],
        busyHint: false,
        retry: [],
      };
      await openDrawer({ snapId: id });
      showResult(rr, false);
    }
  }

  // ---- 删除一条快照 / 清理全部 ----
  function askDelete(s: SnapshotSummary) {
    deleting.value = s;
  }
  async function confirmDelete() {
    const s = deleting.value;
    const p = ws.currentPath;
    if (!s || !p) return;
    deleteBusy.value = true;
    try {
      await snapshotDelete(p, s.id);
      deleting.value = null;
      if (expanded.value === s.id) collapse();
      list.value = list.value.filter((x) => x.id !== s.id);
      pod.result({ wcPath: p, tone: "ok", title: () => t("已删除这条快照") });
      void refreshUsage();
    } catch (e) {
      deleting.value = null;
      pod.result({ wcPath: p, tone: "err", title: () => t("删除快照失败"), sub: toCommandError(e).message });
    } finally {
      deleteBusy.value = false;
    }
  }
  async function clearAll(): Promise<boolean> {
    try {
      await snapshotClearAll();
      list.value = [];
      collapse();
      await refreshUsage();
      pod.result({ wcPath: null, tone: "ok", title: () => t("已清空时光机") });
      return true;
    } catch (e) {
      pod.result({ wcPath: null, tone: "err", title: () => t("清理快照失败"), sub: toCommandError(e).message });
      return false;
    }
  }

  // ---- 撤销浮条入口（别的 store 和视图调用） ----
  /** 破坏性操作成功、快照已存好：状态舱进入撤销形态。没有快照 id 就返回 false，由调用方走普通结果。 */
  function offerUndo(p: string, snapshotId: string | null | undefined, title: LiveText, sub?: LiveText): boolean {
    if (!snapshotId) return false;
    pod.undo({
      wcPath: p,
      title,
      sub,
      onUndo: () => void quickUndo(p, snapshotId),
      onView: () => void openDrawer({ snapId: snapshotId }),
    });
    return true;
  }
  /** 更新完成且更新前有本地改动：「撤销更新」进抽屉确认（要联网，必须让用户看清）。普通更新有冲突时状态舱先给「去解决」，撤销在时光机里（有冲突也能撤）。 */
  function offerUpdateUndo(p: string, r: UpdateResult, sub: LiveText = () => t("更新前的本地改动已存快照"), onDetail?: () => void): boolean {
    const id = r.snapshot_id;
    if (!id || r.conflicts.length) return false;
    pod.undo({
      id: `update-result:${p}`,
      wcPath: p,
      title: () => t("已更新到 r{revision}", { revision: r.revision }),
      sub,
      label: () => t("撤销更新"),
      onUndo: () => void openDrawer({ snapId: id, step: "undo" }),
      onView: () => void openDrawer({ snapId: id }),
      onDetail,
    });
    return true;
  }
  /** 删除后：看快照里有几个超过 50 MB 没存。 */
  async function unsavedOf(p: string, id: string): Promise<number> {
    try {
      return (await snapshotDetail(p, id)).unsaved_count;
    } catch {
      return 0;
    }
  }

  return {
    open,
    step,
    tab,
    dir,
    path,
    list,
    phase,
    loadError,
    query,
    retentionDays,
    quotaMb,
    usage,
    expanded,
    details,
    checked,
    pvFile,
    pvMode,
    pv,
    choices,
    busy,
    result,
    deleting,
    deleteBusy,
    marks,
    mark,
    current,
    detail,
    shown,
    used,
    usedRatio,
    previewing,
    pvSnap,
    pvEntry,
    laterFiles,
    directFiles,
    restoreCount,
    reload,
    loadSettings,
    setRetention,
    setQuota,
    refreshUsage,
    openDrawer,
    close,
    toggle,
    collapse,
    expand,
    selectFile,
    exitPreview,
    setMode,
    toggleCheck,
    goConfirm,
    focusCollide,
    goUndo,
    back,
    doRestore,
    retryResult,
    dismissResult,
    quickUndo,
    doUndoUpdate,
    askDelete,
    confirmDelete,
    clearAll,
    offerUndo,
    offerUpdateUndo,
    unsavedOf,
  };
});
