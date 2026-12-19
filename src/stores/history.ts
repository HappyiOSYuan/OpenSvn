import { defineStore } from "pinia";
import { ref } from "vue";

export const DEFAULT_DAYS = 30;
/** `days` 的这个值表示用 `from` / `to` 指定日期范围。 */
export const DAYS_RANGE = -1;

/** Filters and selection of the history page. */
export const useHistoryStore = defineStore("history", () => {
  const search = ref("");
  const author = ref("");
  /** 0 = all time. */
  const days = ref(DEFAULT_DAYS);
  /** 指定日期范围（`days` 为 DAYS_RANGE 时生效），`YYYY-MM-DD`，含当天；可以只填一头。 */
  const from = ref("");
  const to = ref("");
  const selected = ref<number | null>(null);
  const file = ref<string | null>(null);
  const mode = ref<"diff" | "blame">("diff");

  function resetFilters() {
    search.value = "";
    author.value = "";
    days.value = DEFAULT_DAYS;
    from.value = "";
    to.value = "";
  }
  function resetSelection() {
    selected.value = null;
    file.value = null;
  }
  return { search, author, days, from, to, selected, file, mode, resetFilters, resetSelection };
});
