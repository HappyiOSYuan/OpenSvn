import { defineStore } from "pinia";
import { computed, reactive, ref, watch } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { svnInfo, svnLog } from "../api/svn";
import type { SvnLogEntry } from "../api/types";
import { useSettingsStore } from "./settings";
import { useUpfStore } from "./upf";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";

/** 更新到指定版本和「停在 rN」（after-commit handoff 5）。停在哪个版本由 svn_info.pinned_revision 记着（每个工作副本一个）。 */
export const useUptoStore = defineStore("upto", () => {
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const settings = useSettingsStore();
  const upf = useUpfStore();

  const pinned = ref<Record<string, number | null>>({});
  const pinnedCur = computed(() => (ws.currentPath ? pinned.value[ws.currentPath] ?? null : null));
  async function refreshPinned(p: string | null | undefined) {
    if (!p) return;
    try {
      const info = await svnInfo(p);
      pinned.value = { ...pinned.value, [p]: info.pinned_revision ?? null };
    } catch {
      /* the working copy cannot be read: no pin shown */
    }
  }
  watch(
    () => [ws.currentPath, wc.snap(ws.currentPath)?.revision] as const,
    ([p]) => void refreshPinned(p),
    { immediate: true },
  );
  /** 停在 rN 之后，服务器上多出来的提交数。 */
  const behind = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.incoming?.count ?? ws.currentMeta?.incoming ?? 0 : 0));

  // ---- 对话框 ----
  const dlg = reactive({
    open: false,
    text: "",
    recent: [] as SvnLogEntry[],
    head: null as number | null,
    loading: false,
    fromHistory: false,
  });
  const cur = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.revision ?? ws.current?.revision ?? null : null));
  const parsed = computed(() => (/^\d+$/.test(dlg.text.trim()) ? Number(dlg.text.trim()) : null));
  const error = computed(() => {
    const item = dlg.text.trim();
    if (!item) return "";
    if (parsed.value === null) return t("只填数字，比如 3302");
    if (dlg.head !== null && parsed.value > dlg.head) return t("服务器上最新是 r{head}", { head: dlg.head });
    if (parsed.value < 1) return t("版本从 1 开始");
    return "";
  });
  const same = computed(() => parsed.value !== null && parsed.value === cur.value);
  const hint = computed(() => (same.value ? t("工作副本就在这个版本") : ""));
  const canRun = computed(() => parsed.value !== null && !error.value && !same.value && !wc.isBusy);

  async function openDialog(rev?: number | null) {
    const p = ws.currentPath;
    if (!p) return;
    Object.assign(dlg, { open: true, text: rev != null ? String(rev) : "", recent: [], head: null, loading: true });
    try {
      const list = await runWithAuth((c) => svnLog(p, { limit: 6 }, c));
      dlg.recent = list;
      const incHead = wc.snap(p)?.incoming?.head ?? 0;
      dlg.head = Math.max(list[0]?.revision ?? 0, incHead, cur.value ?? 0) || null;
    } catch {
      dlg.head = null;
    } finally {
      dlg.loading = false;
    }
  }
  function closeDialog() {
    dlg.open = false;
  }
  function pick(rev: number) {
    dlg.text = String(rev);
  }
  async function run() {
    const p = ws.currentPath;
    const n = parsed.value;
    if (!p || n === null || !canRun.value) return;
    dlg.open = false;
    await wc.runUpdate(p, false, { revision: n, kind: "upto" });
    await refreshPinned(p);
  }
  async function backToLatest() {
    const p = ws.currentPath;
    if (!p) return;
    await wc.runUpdate(p, false, { kind: "latest" });
    await refreshPinned(p);
  }
  /** 「更新」：先看有没有两边都改的文件（设置里可以关），有就预告，没有照常更新。 */
  async function updateLatest(opts: { manual?: boolean } = {}) {
    const p = ws.currentPath;
    if (!p) return;
    const plain = async () => {
      await wc.runUpdate(p);
      await refreshPinned(p);
    };
    if (opts.manual || settings.updatePreflight) {
      await upf.check(p, { manual: opts.manual, plain });
      return;
    }
    await plain();
  }

  return { pinned, pinnedCur, behind, dlg, cur, parsed, error, hint, same, canRun, refreshPinned, openDialog, closeDialog, pick, run, backToLatest, updateLatest };
});
