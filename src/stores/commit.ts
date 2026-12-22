import { defineStore } from "pinia";
import { ref } from "vue";
import type { CommandError, PrecommitFinding, SvnProgress } from "../api/types";
import type { PostCommitInfo } from "../utils/postCommit";

const DRAFT_PREFIX = "opensvn.draft.";

/** Where the pre-commit check is: nothing, scanning, the review layer, the final confirmation, or a failed scan. */
export type PcStage = "idle" | "checking" | "review" | "confirm" | "failed";
export type PcFinding = PrecommitFinding & { id: number };
/** The line the diff preview scrolls to after "查看位置". */
export interface PcLocate {
  file: string;
  line: number;
  kind: "secret" | "debug";
  rule: string | null;
}

/** Commit page state: the message draft of each working copy lives in localStorage. */
export const useCommitStore = defineStore("commit", () => {
  const drafts = ref<Record<string, string>>({});
  /** Files the user unchecked, per working copy (everything else commitable is checked). */
  const unchecked = ref<Record<string, string[]>>({});
  /** 提交范围：每个工作副本一个，分组名；没有 = 全部改动。 */
  const scope = ref<Record<string, string | null>>({});
  const focus = ref<string | null>(null);
  const submitting = ref(false);
  /** Latest commit progress from svn while submitting; null until svn reports. */
  const progress = ref<SvnProgress | null>(null);
  const error = ref<CommandError | null>(null);
  const historyOpen = ref(false);
  /** What the server's post-commit said, by transfer session (shown on the "已提交" card). */
  const postCommit = ref<Record<string, PostCommitInfo>>({});

  // ---- pre-commit check ----
  const stage = ref<PcStage>("idle");
  /** The last report; handled ones (unchecked / added in the review layer) are listed in `removed`. */
  const findings = ref<PcFinding[]>([]);
  const removed = ref<number[]>([]);
  /** Expanded state of the same-file groups, key `kind\0file`. */
  const groupOpen = ref<Record<string, boolean>>({});
  const locate = ref<PcLocate | null>(null);
  /** Started from "重新检查": no commit after a clean result. */
  const recheckOnly = ref(false);
  const checkError = ref<CommandError | null>(null);

  function draft(path: string): string {
    if (!(path in drafts.value)) drafts.value[path] = localStorage.getItem(DRAFT_PREFIX + path) ?? "";
    return drafts.value[path];
  }
  function setDraft(path: string, text: string) {
    drafts.value[path] = text;
    if (text) localStorage.setItem(DRAFT_PREFIX + path, text);
    else localStorage.removeItem(DRAFT_PREFIX + path);
  }
  function scopeOf(path: string): string | null {
    return scope.value[path] ?? null;
  }
  function setScope(path: string, name: string | null) {
    scope.value[path] = name;
  }
  function setUnchecked(path: string, files: string[]) {
    unchecked.value[path] = files;
  }

  /** Same-file debug hits are grouped; secrets always open, debug groups open while few lines are shown. */
  function setReport(list: PrecommitFinding[]) {
    findings.value = list.map((f, id) => ({ ...f, id }));
    removed.value = [];
    const groups = new Map<string, PcFinding[]>();
    for (const f of findings.value) {
      if (f.kind !== "secret" && f.kind !== "debug") continue;
      const k = `${f.kind}\0${f.file}`;
      groups.set(k, [...(groups.get(k) ?? []), f]);
    }
    const open: Record<string, boolean> = {};
    const multi = [...groups.entries()].filter(([, v]) => v.length >= 2);
    const debugRows = multi.filter(([k]) => k.startsWith("debug")).reduce((n, [, v]) => n + v.length, 0);
    let firstDebug = true;
    for (const [k] of multi) {
      if (k.startsWith("secret")) open[k] = true;
      else {
        open[k] = debugRows <= 8 || firstDebug;
        firstDebug = false;
      }
    }
    groupOpen.value = open;
  }
  function clearReport() {
    findings.value = [];
    removed.value = [];
    groupOpen.value = {};
  }
  /** Back to a plain commit page: leaving the page, switching working copy, a finished commit. */
  function resetCheck() {
    stage.value = "idle";
    locate.value = null;
    checkError.value = null;
    recheckOnly.value = false;
    clearReport();
  }

  return {
    drafts,
    unchecked,
    scope,
    scopeOf,
    setScope,
    focus,
    submitting,
    progress,
    error,
    historyOpen,
    postCommit,
    stage,
    findings,
    removed,
    groupOpen,
    locate,
    recheckOnly,
    checkError,
    draft,
    setDraft,
    setUnchecked,
    setReport,
    clearReport,
    resetCheck,
  };
});
