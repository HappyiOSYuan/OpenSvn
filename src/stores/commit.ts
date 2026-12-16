import { defineStore } from "pinia";
import { ref } from "vue";
import type { CommandError, SvnProgress } from "../api/types";

const DRAFT_PREFIX = "opensvn.draft.";

/** Commit page state: the message draft of each working copy lives in localStorage. */
export const useCommitStore = defineStore("commit", () => {
  const drafts = ref<Record<string, string>>({});
  /** Files the user unchecked, per working copy (everything else commitable is checked). */
  const unchecked = ref<Record<string, string[]>>({});
  const focus = ref<string | null>(null);
  const submitting = ref(false);
  /** Latest commit progress from svn while submitting; null until svn reports. */
  const progress = ref<SvnProgress | null>(null);
  const error = ref<CommandError | null>(null);
  const historyOpen = ref(false);

  function draft(path: string): string {
    if (!(path in drafts.value)) drafts.value[path] = localStorage.getItem(DRAFT_PREFIX + path) ?? "";
    return drafts.value[path];
  }
  function setDraft(path: string, text: string) {
    drafts.value[path] = text;
    if (text) localStorage.setItem(DRAFT_PREFIX + path, text);
    else localStorage.removeItem(DRAFT_PREFIX + path);
  }
  function setUnchecked(path: string, files: string[]) {
    unchecked.value[path] = files;
  }

  return { drafts, unchecked, focus, submitting, progress, error, historyOpen, draft, setDraft, setUnchecked };
});
