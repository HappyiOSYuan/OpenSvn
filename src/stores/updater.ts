import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { DEFAULT_UPDATE_PREFS, type UpdateInstallResult, type UpdatePrefs, type UpdateRelease, type UpdateSnapshot, type UpdateState } from "../api/updateTypes";
import { LEVEL, usePodStore } from "./pod";
import { useVerifyStore } from "./verify";
import { useCommitStore } from "./commit";
import { useHooksStore } from "./hooks";
import { useUiStore } from "./ui";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";
import { t } from "../i18n";

/** What the sidebar capsule shows; null draws nothing. */
export type UpdateRow = "avail" | "dl" | "ready" | "fail" | null;

/**
 * 更新提醒和自动更新的前端状态：状态机在主进程（electron/updater.ts），这里订阅 `update:state`、转发操作，
 * 并管理界面：更新说明面板开关、重启前的「有操作在进行」判断。
 */
export const useUpdaterStore = defineStore("updater", () => {
  const state = ref<UpdateState>({ kind: "idle" });
  const prefs = ref<UpdatePrefs>({ ...DEFAULT_UPDATE_PREFS });
  const current = ref("");
  /** False in dev builds, where nothing is checked. */
  const enabled = ref(false);
  /** Message of the last failed automatic check (not an error state). */
  const lastCheckError = ref("");
  const release = ref<UpdateRelease | null>(null);
  const lastCheckedAt = ref(0);
  const platform = ref<"mac" | "win">(/Win/i.test(navigator.platform) ? "win" : "mac");
  /** A manual check from the settings page is running. */
  const manualChecking = ref(false);
  /** Result of the last manual check, for the line under "检查更新" in settings. */
  const manualResult = ref<"latest" | "found" | "failed" | null>(null);
  let off: (() => void) | null = null;

  // ---- notes panel and restart guard ----
  const panelOpen = ref(false);
  /** The dialog popped up by itself: it takes the focus without picking a button. */
  const autoOpened = ref(false);
  /** The user pressed "重启并更新" while an svn operation ran: the panel warns, and the pod tells when it is done. */
  const blocked = ref(false);

  const bridge = () => window.opensvn?.update;

  function apply(snap: UpdateSnapshot) {
    state.value = snap.state;
    prefs.value = snap.prefs;
    current.value = snap.current;
    enabled.value = snap.enabled;
    lastCheckError.value = snap.lastCheckError;
    release.value = snap.release;
    lastCheckedAt.value = snap.lastCheckedAt;
    platform.value = snap.platform;
    if (snap.state.kind !== "ready") blocked.value = false;
  }

  /** Read the current state and follow changes. Safe to call more than once. */
  async function init() {
    const b = bridge();
    if (!b || off) return;
    off = b.onState(apply);
    apply(await b.getState());
  }

  /** The version a banner would talk about: found, downloading or ready. */
  const version = computed(() => {
    const s = state.value;
    return s.kind === "available" || s.kind === "downloading" || s.kind === "ready" || (s.kind === "error" && s.version) ? (s as { version: string }).version : "";
  });
  const skipped = computed(() => !!version.value && version.value === prefs.value.update_skipped_version);

  const row = computed<UpdateRow>(() => {
    const s = state.value;
    if (!enabled.value) return null;
    if (s.kind === "available") return skipped.value ? null : "avail";
    if (s.kind === "downloading") return "dl";
    if (s.kind === "ready") return "ready";
    if (s.kind === "error") return "fail";
    return null;
  });
  /** Worth showing a reminder. */
  const hasUpdate = computed(() => row.value !== null);

  // ---- svn work in progress (restarting would cut it off) ----
  const pod = usePodStore();
  const verify = useVerifyStore();
  const commit = useCommitStore();
  const wcStore = useWcStore();
  const ui = useUiStore();
  const ws = useWorkspaceStore();
  const hooks = useHooksStore();

  const wcName = (path: string | null | undefined) => ws.list.find((w) => w.path === path)?.name ?? t("工作副本");

  /**
   * What a restart would cut off or lose, as one sentence; null when there is nothing.
   * `unsaved`: not an operation but unsaved text, so the words around it differ.
   */
  const busyOp = computed<{ text: string; wcPath: string | null; unsaved?: boolean } | null>(() => {
    if (hooks.dirty) return { text: t("钩子页有没保存的改动"), wcPath: null, unsaved: true };
    if (commit.submitting) {
      const p = commit.progress;
      const n = p?.phase === "transmit" && p.files_total ? t("（{done} / {total} 个文件）", { done: p.files_done ?? 0, total: p.files_total }) : "";
      return { text: t("{name}正在提交{progress}", { name: wcName(ws.currentPath), progress: n }), wcPath: ws.currentPath };
    }
    if (ui.checkout.phase === "running" || ui.checkout.phase === "cancelling") return { text: t("正在检出"), wcPath: null };
    if (verify.anyRunning) return { text: t("仓库检查还在进行"), wcPath: null };
    const u = wcStore.updating;
    if (u) return { text: t("{name}正在更新{progress}", { name: wcName(u.path), progress: u.filesDone ? t("（已更新 {n} 个文件）", { n: u.filesDone }) : "" }), wcPath: u.path };
    const task = pod.entries.find((e) => e.level === LEVEL.task);
    if (task) return { text: `${task.wcPath ? wcName(task.wcPath) : ""}${task.title}${task.sub ? t("（{detail}）", { detail: task.sub }) : ""}`, wcPath: task.wcPath };
    return null;
  });

  // ---- actions ----
  const check = () => bridge()?.check();
  const download = () => bridge()?.download();
  const cancel = () => bridge()?.cancel();
  const skip = (v: string) => bridge()?.skip(v);
  /** "下载安装包": the GitHub release page in the browser. */
  const openRelease = () => bridge()?.openRelease();
  async function setPrefs(patch: Partial<UpdatePrefs>) {
    const next = await bridge()?.setPrefs(patch);
    if (next) prefs.value = next;
  }
  /** The version the dialog would pop up for now; "" when there is nothing to pop up. */
  const promptVersion = computed(() => {
    const s = state.value;
    if (!enabled.value || !version.value || skipped.value) return "";
    // With automatic download "available" only lasts until the download starts: wait for "ready".
    const due = s.kind === "ready" || (s.kind === "available" && !prefs.value.update_auto_download) || (s.kind === "error" && s.errorKind === "location");
    return due ? version.value : "";
  });
  function markPrompted() {
    const v = promptVersion.value;
    if (v && prefs.value.update_prompted_version !== v) void setPrefs({ update_prompted_version: v });
  }
  /** Opened by the user (sidebar label, settings, status pod). */
  function openPanel() {
    autoOpened.value = false;
    panelOpen.value = true;
    markPrompted();
  }
  /** Popped up by itself (useUpdatePrompt). */
  function popUp() {
    autoOpened.value = true;
    panelOpen.value = true;
    markPrompted();
  }
  const closePanel = () => {
    panelOpen.value = false;
  };

  /** Settings: "检查更新". */
  async function checkNow() {
    manualChecking.value = true;
    manualResult.value = null;
    try {
      await bridge()?.check();
    } finally {
      manualChecking.value = false;
      const s = state.value;
      manualResult.value = s.kind === "error" && s.phase === "check" ? "failed" : s.kind === "up-to-date" ? "latest" : s.kind === "idle" ? null : "found";
    }
  }

  /** "重启并更新": refuses while an svn operation runs (then `blocked` is set and the panel warns). */
  async function restart(): Promise<UpdateInstallResult> {
    if (busyOp.value) {
      blocked.value = true;
      panelOpen.value = true;
      return { ok: false, busy: true };
    }
    const r = (await bridge()?.install()) ?? { ok: false as const };
    if (!r.ok && r.busy) {
      blocked.value = true;
      panelOpen.value = true;
    }
    return r;
  }

  return { state, prefs, current, enabled, lastCheckError, release, lastCheckedAt, platform, manualChecking, manualResult, panelOpen, autoOpened, promptVersion, popUp, markPrompted, blocked, version, skipped, row, hasUpdate, busyOp, init, check, checkNow, download, cancel, restart, skip, openRelease, setPrefs, openPanel, closePanel };
});
