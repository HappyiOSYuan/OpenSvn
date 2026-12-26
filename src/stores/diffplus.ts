import { defineStore } from "pinia";
import { computed, reactive, ref } from "vue";
import { extToolDiff, extToolMerge, extToolsDetect, snapshotRestore, svnDiff, svnResolveWorking, svnRevertHunk, toCommandError } from "../api/svn";
import type { ChangeGroup, CompareSide, ExtTool, ExtToolsReport } from "../api/types";
import { fileManagerName } from "../utils/conflict";
import { useConflictStore } from "./conflict";
import { usePodStore } from "./pod";
import { useSettingsStore } from "./settings";
import { useTmStore } from "./timemachine";
import { useWcStore } from "./wc";
import { useWsViewStore } from "./wsView";
import { t } from "../i18n";

const nameOf = (f: string) => f.split("/").pop() || f;

/** What the diff of a file is being opened for in the external tool. */
export interface ExtContext {
  wcPath: string;
  file: string;
  /** A commit (svn diff -c). */
  rev?: number | null;
  /** A comparison. */
  revA?: number | null;
  revB?: CompareSide | null;
}

/** 差异增强（2.2.0）：还原这一处、外部比较工具的检测和打开。补丁在 patch store，冲突在 conflict 页。 */
export const useDpStore = defineStore("diffplus", () => {
  const pod = usePodStore();
  const wc = useWcStore();
  const settings = useSettingsStore();
  const tm = useTmStore();

  // ---- 还原这一处 ----
  const reverting = ref(false);
  async function revertHunk(wcPath: string, file: string, place: ChangeGroup, fingerprint: string, o: { rev: number | null; last: boolean }): Promise<boolean> {
    if (reverting.value) return false;
    reverting.value = true;
    const name = nameOf(file);
    const view = useWsViewStore();
    try {
      const r = await svnRevertHunk(wcPath, file, place, fingerprint);
      const line = place.new_count > 0 || place.new_start > 0 ? place.new_start : place.old_start;
      const id = r.snapshot_id;
      const base = o.rev != null ? `r${o.rev}` : t("基准版本");
      const title = o.last ? () => t("{name} 已经没有改动了", { name }) : () => t("已还原这一处改动");
      const sub = o.last ? () => t("最后一处改回了 {base} 的样子，从列表里移走了", { base }) : () => t("{name} 第 {line} 行", { name, line });
      if (id) {
        pod.undo({
          wcPath,
          title,
          sub,
          onUndo: () => void undoHunk(wcPath, file, id),
          onView: () => void tm.openDrawer({ snapId: id }),
          viewLabel: () => t("在时光机里看"),
        });
      } else pod.result({ wcPath, tone: "ok", title, sub });
      await wc.refresh(wcPath);
      view.stamp++;
      return true;
    } catch (e) {
      const err = toCommandError(e);
      pod.result({
        wcPath,
        tone: "warn",
        title: () => t("没能还原这一处"),
        sub: err.kind === "stale_diff" || err.kind === "patch_failed" ? () => t("{name} 在显示差异之后又改过，差异已刷新，再点一次", { name }) : err.message,
        persistent: true,
      });
      view.stamp++;
      return false;
    } finally {
      reverting.value = false;
    }
  }
  async function undoHunk(wcPath: string, file: string, snapshotId: string) {
    try {
      const r = await snapshotRestore(wcPath, snapshotId, [file], {});
      if (r.files[0]?.status === "kept") {
        pod.result({ wcPath, tone: "warn", title: () => t("没有退回"), sub: () => t("{name} 在还原之后又改过，到时光机里选择怎么处理", { name: nameOf(file) }), persistent: true });
      } else pod.result({ wcPath, tone: "ok", title: () => t("已退回到还原之前"), sub: () => t("这一处改动回来了"), ttl: 3000 });
    } catch (e) {
      pod.result({ wcPath, tone: "err", title: () => t("没能退回"), sub: toCommandError(e).message, persistent: true });
    }
    await wc.refresh(wcPath);
    useWsViewStore().stamp++;
  }

  // ---- 外部工具 ----
  const report = ref<ExtToolsReport | null>(null);
  const detecting = ref(false);
  async function detect(force = false) {
    if (detecting.value || (report.value && !force)) return;
    detecting.value = true;
    try {
      report.value = await extToolsDetect();
    } catch {
      report.value = report.value ?? { platform: "macos", tools: [] };
    } finally {
      detecting.value = false;
    }
  }
  const tools = computed<ExtTool[]>(() => report.value?.tools ?? []);
  const found = computed(() => tools.value.filter((item) => item.found));
  const toolById = (id: string) => tools.value.find((item) => item.id === id) ?? null;
  /** The tool the compare button uses: a name, or null when none is chosen. */
  const diffName = computed(() => {
    const item = settings.extTools.diff_tool;
    if (item === "none") return null;
    if (item === "custom") return t("自定义命令");
    return toolById(item)?.name ?? null;
  });
  /** Resolve conflicts: "same" follows the compare tool. */
  const mergeId = computed(() => (settings.extTools.merge_tool === "same" ? settings.extTools.diff_tool : settings.extTools.merge_tool));
  const mergeName = computed(() => {
    const item = mergeId.value;
    if (item === "none") return null;
    if (item === "custom") return settings.extTools.custom_merge.trim() ? t("自定义命令") : null;
    return toolById(item)?.name ?? null;
  });
  const mergeCanDo = computed(() => {
    const item = mergeId.value;
    if (item === "none") return false;
    if (item === "custom") return !!settings.extTools.custom_merge.trim();
    return !!toolById(item)?.can_merge;
  });

  const watching = ref<{ ctx: ExtContext; tool: string; stat: string } | null>(null);
  const statOf = (d: { added: number; removed: number }) => `${d.added}:${d.removed}`;

  /** Open the file's diff in a tool (`tool` given: remember nothing, just use it). Returns false when it did not open. */
  async function openDiff(ctx: ExtContext, tool?: string | null): Promise<boolean> {
    await detect();
    const item = tool ?? (settings.extTools.diff_tool === "none" ? null : settings.extTools.diff_tool);
    const name = item === "custom" ? t("自定义命令") : item ? (toolById(item)?.name ?? item) : t("外部工具");
    try {
      await extToolDiff(ctx.wcPath, ctx.file, { rev: ctx.rev, revA: ctx.revA, revB: ctx.revB, tool: tool ?? null });
    } catch (e) {
      const err = toCommandError(e);
      pod.result({
        wcPath: ctx.wcPath,
        tone: "err",
        title: () => t("没能打开 {name}", { name }),
        sub: err.message,
        persistent: true,
        buttons: [{ label: () => t("去设置"), kind: "secondary", run: () => void goSettings() }],
      });
      return false;
    }
    const inWc = ctx.rev == null && ctx.revA == null;
    pod.result({
      wcPath: ctx.wcPath,
      tone: "ok",
      title: () => t("已在 {name} 打开 {name2}", { name, name2: nameOf(ctx.file) }),
      sub: inWc ? () => t("右边就是工作副本里的文件，在 {name} 里改了会直接保存", { name }) : () => t("两边都是只读的临时文件，标题里有修订号"),
      ttl: 6000,
    });
    if (inWc) {
      try {
        const d = await svnDiff(ctx.wcPath, ctx.file);
        watching.value = { ctx, tool: name, stat: statOf(d) };
      } catch {
        watching.value = null;
      }
    }
    return true;
  }

  /** The window came back: when the file was changed in the tool, say so and reload the diff. */
  async function windowBack() {
    const w = watching.value;
    if (!w) return;
    try {
      const d = await svnDiff(w.ctx.wcPath, w.ctx.file);
      if (statOf(d) === w.stat) return;
      watching.value = { ...w, stat: statOf(d) };
      pod.result({ wcPath: w.ctx.wcPath, tone: "ok", title: () => t("{name} 在 {tool} 里改过", { name: nameOf(w.ctx.file), tool: w.tool }), sub: () => t("差异已刷新"), ttl: 4000 });
      await wc.refresh(w.ctx.wcPath);
      useWsViewStore().stamp++;
    } catch {
      /* the diff cannot be read now: leave it */
    }
  }

  let goSettings: () => Promise<void> = async () => undefined;
  /** The router hook (set once by the app) so the stores can send the user to the settings page. */
  function setSettingsRoute(fn: () => Promise<void>) {
    goSettings = fn;
  }

  // ---- 冲突页：三方合并 ----
  const cf = useConflictStore();
  interface MergeState {
    phase: "waiting" | "done" | "left";
    tool: string;
    wcPath: string;
    file: string;
    left: number | null;
    right: number | null;
    remaining: number;
    markers: number[];
    changed: boolean;
  }
  const merges = reactive<Record<string, MergeState>>({});
  const mergeKey = (wcPath: string, file: string) => `${wcPath}\u0000${file}`;
  /** The "choose a tool" popover of the conflict page is open. */
  const mergePop = ref(false);
  const POD = (file: string) => `ext-merge:${file}`;

  async function startMerge(wcPath: string, file: string, revs: { left: number | null; right: number | null }, tool?: string | null): Promise<void> {
    await detect();
    const id = tool ?? mergeId.value;
    const name = id === "custom" ? t("自定义命令") : (toolById(id)?.name ?? t("外部工具"));
    const k = mergeKey(wcPath, file);
    merges[k] = { phase: "waiting", tool: name, wcPath, file, left: revs.left, right: revs.right, remaining: 0, markers: [], changed: false };
    pod.conflict({ id: POD(file), tone: "spin", title: () => t("等 {name} 关闭", { name }), sub: () => t("改好后保存并关闭，回到这里标记已解决"), progress: null });
    try {
      const r = await extToolMerge(wcPath, file, tool ?? null);
      pod.clear(POD(file));
      merges[k] = { ...merges[k], phase: r.remaining === 0 ? "done" : "left", remaining: r.remaining, markers: r.marker_lines, changed: r.file_changed };
    } catch (e) {
      pod.clear(POD(file));
      delete merges[k];
      const err = toCommandError(e);
      pod.result({ wcPath, tone: "err", title: () => t("没能打开 {name}", { name }), sub: err.message, persistent: true, buttons: [{ label: () => t("去设置"), kind: "secondary", run: () => void goSettings() }] });
    }
  }
  /** "回到 OpenSvn 里解决": the card goes away, the conflict starts from the file as svn left it. */
  function leaveMerge(wcPath: string, file: string) {
    pod.clear(POD(file));
    delete merges[mergeKey(wcPath, file)];
    void cf.load(wcPath, file, true);
  }
  async function markMerged(wcPath: string, file: string) {
    try {
      await svnResolveWorking(wcPath, [file]);
    } catch (e) {
      pod.result({ wcPath, tone: "err", title: () => t("没能标记已解决"), sub: toCommandError(e).message, persistent: true });
      return;
    }
    pod.clear(POD(file));
    delete merges[mergeKey(wcPath, file)];
    pod.result({ wcPath, tone: "ok", title: () => t("已标记解决 {name}", { name: nameOf(file) }), sub: "svn resolve --accept working", ttl: 4000 });
    await cf.afterResolved(wcPath, file, t("已解决"));
  }

  const platformKey = computed(() => (/Mac/i.test(navigator.platform) ? "⌘⇧D" : "Ctrl+Shift+D"));
  const manager = fileManagerName;

  return {
    reverting,
    revertHunk,
    report,
    detecting,
    detect,
    tools,
    found,
    toolById,
    diffName,
    mergeId,
    mergeName,
    mergeCanDo,
    openDiff,
    windowBack,
    setSettingsRoute,
    merges,
    mergeKey,
    mergePop,
    startMerge,
    leaveMerge,
    markMerged,
    platformKey,
    manager,
  };
});
