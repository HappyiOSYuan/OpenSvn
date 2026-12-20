import { defineStore } from "pinia";
import { ref } from "vue";
import { cmdlogList } from "../api/svn";

export type LogResult = "all" | "failed" | "slow";

/** What the command log screen shows: set by whoever opens it (the sidebar card, the error box), read by the screen. */
export const useCmdlogStore = defineStore("cmdlog", () => {
  const wc = ref("");
  const query = ref("");
  const result = ref<LogResult>("all");
  const selected = ref<number | null>(null);

  function reset() {
    wc.value = "";
    query.value = "";
    result.value = "all";
  }
  /** Open the screen, optionally for one working copy. */
  function openFor(o: { wc?: string; selected?: number | null } = {}) {
    reset();
    wc.value = o.wc ?? "";
    selected.value = o.selected ?? null;
    window.location.hash = "#/log";
  }
  /** The newest failed call (a raw error box links here); falls back to the whole log when none failed. */
  async function openLatestFailed() {
    try {
      const page = await cmdlogList({ result: "failed" }, 0, 1);
      openFor({ selected: page.items[0]?.id ?? null });
    } catch {
      openFor();
    }
  }
  return { wc, query, result, selected, reset, openFor, openLatestFailed };
});
