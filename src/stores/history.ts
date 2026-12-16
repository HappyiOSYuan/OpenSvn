import { defineStore } from "pinia";
import { ref } from "vue";

export const DEFAULT_DAYS = 30;

/** Filters and selection of the history page. */
export const useHistoryStore = defineStore("history", () => {
  const search = ref("");
  const author = ref("");
  /** 0 = all time. */
  const days = ref(DEFAULT_DAYS);
  const selected = ref<number | null>(null);
  const file = ref<string | null>(null);
  const mode = ref<"diff" | "blame">("diff");

  function resetFilters() {
    search.value = "";
    author.value = "";
    days.value = DEFAULT_DAYS;
  }
  function resetSelection() {
    selected.value = null;
    file.value = null;
  }
  return { search, author, days, selected, file, mode, resetFilters, resetSelection };
});
