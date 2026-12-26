import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { keptLocalList, toCommandError, updatePreflight, updatePreflightDiff } from "../api/svn";
import type { DiffFile, Preflight, PreflightChoice, PreflightFile, UpdateChoicesResult } from "../api/types";
import { usePodStore } from "./pod";
import { useSettingsStore } from "./settings";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";
import { clauses } from "../i18n";

/**
 * 更新前冲突预告（2.5.0）：点「更新」先看服务器改了哪些你也改过的文件，逐个定以哪边为准，
 * 再整个工作副本一次更新到同一个版本。检查、预告、执行后的结果说明都在这里；界面在
 * components/preflight/。类名前缀 .upf-。
 */
export interface UpfDetail {
  phase: "loading" | "ready" | "error";
  local: DiffFile | null;
  server: DiffFile | null;
  error?: string;
}
export interface UpfRun {
  path: string;
  pf: Preflight;
  choices: Record<string, PreflightChoice>;
  res: UpdateChoicesResult;
}

const CHECK = (p: string) => `upf-check:${p}`;
const POD = (p: string) => `upf:${p}`;
const reduced = () => document.documentElement.classList.contains("rm") || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms));

export const useUpfStore = defineStore("upf", () => {
  const pod = usePodStore();
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const settings = useSettingsStore();

  // ---- 预告浮层 ----
  const panel = reactive({
    open: false,
    leaving: false,
    path: "" as string,
    pf: null as Preflight | null,
    choices: {} as Record<string, PreflightChoice>,
    sel: [] as string[],
    openRows: [] as string[],
    tab: {} as Record<string, "pair" | "local" | "server">,
    detail: {} as Record<string, UpfDetail>,
    delay: {} as Record<string, number>,
  });
  /** 检查期间（状态舱「正在看服务器上改了什么」）。 */
  const checking = ref<string | null>(null);

  const files = computed<PreflightFile[]>(() => panel.pf?.files ?? []);
  const risk = computed(() => files.value.filter((f) => f.overlap));
  const calm = computed(() => files.value.filter((f) => !f.overlap));
  const choiceOf = (f: PreflightFile): PreflightChoice => panel.choices[f.path] ?? "later";
  const counts = computed(() => {
    const c = { local: 0, server: 0, later: 0 };
    for (const f of files.value) c[choiceOf(f)]++;
    return c;
  });
  /** 还会冲突的预计数：要冲突的文件里选了「更新后再看」的。 */
  const expectConflicts = computed(() => files.value.filter((f) => f.overlap && choiceOf(f) === "later").length);
  const summary = computed(() => {
    const c = counts.value;
    const parts: string[] = [];
    if (c.local) parts.push(t("以本地为准 {local} 个", { local: c.local }));
    if (c.server) parts.push(t("以服务器为准 {server} 个", { server: c.server }));
    if (c.later) parts.push(t("更新后再看 {later} 个", { later: c.later }));
    return clauses(parts);
  });

  function syncPod() {
    if (!panel.open || !panel.pf) return;
    const target = panel.pf.target;
    pod.check({ id: POD(panel.path), wcPath: panel.path, tone: "info", title: () => t("将更新到 r{target}", { target }), sub: () => summary.value });
  }
  watch(summary, syncPod);

  // ---- 检查 ----
  /**
   * 点「更新」或菜单里的「先看看会和哪些文件冲突…」。manual：没有两边都改的文件时不更新，只说一声。
   * plain：没有要预告的就照常更新（和 2.4.0 一样）。
   */
  async function check(path: string, opts: { manual?: boolean; plain: () => Promise<unknown> }) {
    if (checking.value || panel.open || wc.isBusy) return;
    checking.value = path;
    const snap = wc.snap(path);
    const head = snap?.incoming?.head;
    const id = CHECK(path);
    const baseRev = snap?.revision;
    pod.task({ id, wcPath: path, title: () => t("正在看服务器上改了什么"), sub: head && baseRev ? () => t("r{revision} → r{head}，对照你的本地改动", { revision: baseRev, head }) : () => t("对照你的本地改动"), sideText: () => t("正在检查更新…") });
    let pf: Preflight;
    try {
      pf = await runWithAuth((c) => updatePreflight(path, c), { action: t("检查更新") });
    } catch (e) {
      pod.clear(id);
      checking.value = null;
      const err = toCommandError(e);
      if (err.kind === "cancelled" || err.kind === "auth_required" || err.kind === "cert_untrusted") return;
      const rid = `upf-fail:${path}`;
      pod.result({
        id: rid,
        wcPath: path,
        tone: "err",
        persistent: true,
        title: () => t("没能检查服务器上的改动"),
        sub: () => t("工作副本没有变化"),
        buttons: [
          { label: () => t("直接更新"), kind: "secondary", run: () => { pod.clear(rid); void opts.plain(); } },
          { label: () => t("重试"), kind: "primary", run: () => { pod.clear(rid); void check(path, opts); } },
        ],
      });
      return;
    }
    if (!pf.files.length) {
      if (opts.manual) {
        pod.clear(id);
        checking.value = null;
        pod.result({ id: `upf-none:${path}`, wcPath: path, tone: "ok", title: () => t("没有两边都改的文件"), sub: pf.target > pf.base ? () => t("更新到 r{target} 不会和你的改动冲突", { target: pf.target }) : () => t("已是最新") });
        return;
      }
      pod.task({ id, wcPath: path, title: () => t("没有两边都改的文件"), sub: () => t("直接更新"), sideText: () => t("正在检查更新…") });
      await sleep(reduced() ? 0 : 450);
      pod.clear(id);
      checking.value = null;
      await opts.plain();
      return;
    }
    pod.clear(id);
    checking.value = null;
    Object.assign(panel, { open: true, leaving: false, path, pf, choices: {}, sel: [], openRows: [], tab: {}, detail: {}, delay: {} });
    for (const f of pf.files) panel.choices[f.path] = "later";
    syncPod();
  }

  function cancel() {
    if (!panel.open || panel.leaving) return;
    panel.open = false;
    pod.clear(POD(panel.path));
  }

  // ---- 选择 ----
  const allowed = (f: PreflightFile, c: PreflightChoice) => f.choices.includes(c);
  function setChoice(f: PreflightFile, c: PreflightChoice) {
    if (!allowed(f, c)) return;
    panel.choices[f.path] = c;
  }
  const picked = computed(() => files.value.filter((f) => panel.sel.includes(f.path)));
  function toggleSel(p: string) {
    panel.sel = panel.sel.includes(p) ? panel.sel.filter((x) => x !== p) : [...panel.sel, p];
  }
  const allSel = computed(() => files.value.length > 0 && panel.sel.length === files.value.length);
  function toggleAll() {
    panel.sel = allSel.value ? [] : files.value.map((f) => f.path);
  }
  /** 批量设：有勾选设勾选的，没有设全部；这一项选不了的文件保持原来的选择。 */
  function batch(c: PreflightChoice) {
    const list = picked.value.length ? picked.value : files.value;
    let i = 0;
    const delay: Record<string, number> = {};
    for (const f of list) {
      if (!allowed(f, c) || panel.choices[f.path] === c) continue;
      delay[f.path] = Math.min(i++, 5) * 30;
      panel.choices[f.path] = c;
    }
    if (!reduced()) {
      panel.delay = delay;
      window.setTimeout(() => (panel.delay = {}), 500);
    }
  }
  /** 批量设成 c 时选不了的文件数。 */
  const skipped = (c: PreflightChoice) => (picked.value.length ? picked.value : files.value).filter((f) => !allowed(f, c)).length;

  // ---- 展开一行：两边的差异 ----
  function toggleRow(f: PreflightFile) {
    if (panel.openRows.includes(f.path)) {
      panel.openRows = panel.openRows.filter((x) => x !== f.path);
      return;
    }
    panel.openRows = [...panel.openRows, f.path];
    panel.tab[f.path] ??= "pair";
    if (!panel.detail[f.path]) void loadDetail(f);
  }
  async function loadDetail(f: PreflightFile) {
    const path = panel.path;
    const target = panel.pf?.target ?? null;
    panel.detail[f.path] = { phase: "loading", local: null, server: null };
    try {
      const [local, server] = await Promise.all([
        f.local_status === "deleted" || f.local_status === "same_name_added" ? Promise.resolve(null) : runWithAuth((c) => updatePreflightDiff(path, f.path, "local", null, c)).catch(() => null),
        runWithAuth((c) => updatePreflightDiff(path, f.path, "server", target, c)).catch(() => null),
      ]);
      if (panel.path !== path) return;
      panel.detail[f.path] = { phase: "ready", local, server };
    } catch (e) {
      panel.detail[f.path] = { phase: "error", local: null, server: null, error: toCommandError(e).message };
    }
  }
  function retryDetail(f: PreflightFile) {
    void loadDetail(f);
  }

  // ---- 执行 ----
  const lastRun = reactive<Record<string, UpfRun>>({});
  const pending: Record<string, { pf: Preflight; choices: Record<string, PreflightChoice> }> = {};
  /** 更新完成（状态舱的结果监听调用）：把预告和结果配成一份，结果说明和撤销都读它。 */
  function finish(path: string, res: UpdateChoicesResult): UpfRun | null {
    const p = pending[path];
    if (!p) return null;
    lastRun[path] = { path, pf: p.pf, choices: p.choices, res };
    return lastRun[path];
  }
  const result = reactive({ open: false, path: "" });
  async function run() {
    const pf = panel.pf;
    if (!pf || panel.leaving) return;
    const path = panel.path;
    const choices: Record<string, PreflightChoice> = {};
    for (const f of pf.files) choices[f.path] = choiceOf(f);
    const send: Record<string, PreflightChoice> = {};
    for (const [k, v] of Object.entries(choices)) if (v !== "later") send[k] = v;
    panel.leaving = true;
    await sleep(reduced() ? 120 : 220);
    panel.open = false;
    panel.leaving = false;
    pod.clear(POD(path));
    pending[path] = { pf: JSON.parse(JSON.stringify(pf)) as Preflight, choices };
    await wc.runUpdate(path, false, { revision: pf.target, kind: "choices", choices: send });
    delete pending[path];
    void loadKept(path);
  }

  function openResult(path: string) {
    if (!lastRun[path]) return;
    result.path = path;
    result.open = true;
  }
  function closeResult() {
    result.open = false;
  }
  /** 撤销这次更新后：结果说明作废。 */
  function forget(path: string) {
    delete lastRun[path];
    result.open = false;
  }
  /** 这次更新（快照 id）对应的预告运行记录。 */
  const runOfSnap = (path: string, snapId: string | null | undefined) => {
    const r = lastRun[path];
    return r && snapId && r.res.snapshot_id === snapId ? r : null;
  };

  // ---- 「你也改过 N 个」 ----
  const bothOf = (path: string | null | undefined): number => {
    if (!path) return 0;
    return wc.snap(path)?.incoming?.both ?? ws.meta[path]?.incomingBoth ?? 0;
  };
  const enabled = computed(() => settings.updatePreflight);

  // ---- 历史：哪次提交改到了你也改过的文件 ----
  const hist = ref<Record<string, { head: number; files: string[]; byRev: Record<number, number> }>>({});
  /** 历史页打开且有新提交时调用：静默读一次预告，不弹登录。 */
  async function loadOverlap(path: string | null | undefined) {
    if (!path) return;
    const head = wc.snap(path)?.incoming?.head ?? 0;
    if (hist.value[path]?.head === head) return;
    try {
      const pf = await updatePreflight(path);
      const byRev: Record<number, number> = {};
      for (const f of pf.files) for (const c of f.incoming) byRev[c.revision] = (byRev[c.revision] ?? 0) + 1;
      hist.value = { ...hist.value, [path]: { head, files: pf.files.map((f) => f.path), byRev } };
    } catch {
      /* offline or login needed: no marks */
    }
  }
  const overlapRev = (path: string | null | undefined, rev: number): number => (path ? hist.value[path]?.byRev[rev] ?? 0 : 0);
  const overlapTotal = (path: string | null | undefined): number => (path ? hist.value[path]?.files.length ?? 0 : 0);
  /** 仓库里的文件路径（可能带前导 / 和分支前缀）是不是预告里的某个文件。 */
  const overlapFile = (path: string | null | undefined, repoPath: string): boolean => {
    const list = path ? hist.value[path]?.files ?? [] : [];
    const rp = repoPath.replace(/^\/+/, "");
    return list.some((f) => rp === f || rp.endsWith(`/${f}`));
  };

  // ---- 提交页：以本地为准留下来的文件 ----
  const kept = ref<Record<string, string[]>>({});
  async function loadKept(path: string | null | undefined) {
    if (!path) return;
    try {
      kept.value = { ...kept.value, [path]: await keptLocalList(path) };
    } catch {
      /* no reminder */
    }
  }
  const keptOf = (path: string | null | undefined): string[] => (path ? kept.value[path] ?? [] : []);

  return {
    panel,
    checking,
    files,
    risk,
    calm,
    counts,
    summary,
    expectConflicts,
    choiceOf,
    allowed,
    setChoice,
    picked,
    toggleSel,
    allSel,
    toggleAll,
    batch,
    skipped,
    toggleRow,
    retryDetail,
    check,
    cancel,
    run,
    result,
    lastRun,
    openResult,
    finish,
    closeResult,
    forget,
    runOfSnap,
    bothOf,
    enabled,
    hist,
    loadOverlap,
    overlapRev,
    overlapTotal,
    overlapFile,
    kept,
    loadKept,
    keptOf,
  };
});
