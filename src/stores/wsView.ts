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
  const confirm = ref<{ kind: "revert" | "delete" | "add" | "cleanup"; files: string[]; busy: boolean } | null>(null);
  /** Multi-select mode (entered by clicking a status badge): every row shows a check box. */
  const multiMode = ref(false);
  /** Collapsed groups of the file list. */
  const fold = ref<Partial<Record<Cat, boolean>>>({});
  const flistH = ref<number | null>(Number(localStorage.getItem(SPLIT_KEY)) || null);
  /** Rows folding away to the left (after a revert, a stash...). */
  const leaving = ref<Set<string>>(new Set());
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
    multiMode.value = false;
    fold.value = {};
  }

  return { selected, focus, anchor, filter, search, diffMode, confirm, multiMode, fold, flistH, leaving, stamp, setFlistH, reset };
});
