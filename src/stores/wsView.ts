import { defineStore } from "pinia";
import { ref } from "vue";
import type { Cat } from "../utils/wc";

const SPLIT_KEY = "opensvn.splitH";

/** UI state of the workspace page, kept in a store so it survives page switches (and demo scenarios can set it). */
export const useWsViewStore = defineStore("wsView", () => {
  const selected = ref<string[]>([]);
  const focus = ref<string | null>(null);
  const anchor = ref<string | null>(null);
  const filter = ref<"all" | Cat>("all");
  const search = ref("");
  /** null = automatic (inline for narrow windows and conflicted files). */
  const diffMode = ref<"split" | "inline" | null>(null);
  const confirm = ref<{ kind: "revert" | "delete"; files: string[]; busy: boolean } | null>(null);
  const flistH = ref<number | null>(Number(localStorage.getItem(SPLIT_KEY)) || null);
  /** Bumped to make the diff reload (after refresh, update, revert...). */
  const stamp = ref(0);

  function setFlistH(h: number | null, persist = false) {
    flistH.value = h;
    if (persist && h) localStorage.setItem(SPLIT_KEY, String(Math.round(h)));
  }

  function reset() {
    selected.value = [];
    focus.value = null;
    anchor.value = null;
    filter.value = "all";
    search.value = "";
    confirm.value = null;
  }

  return { selected, focus, anchor, filter, search, diffMode, confirm, flistH, stamp, setFlistH, reset };
});
