import { defineStore } from "pinia";
import { ref } from "vue";
import type { TimelineTarget } from "../api/types";

/** A lane the timeline was asked to show: a path of the working copy, or an address in the repository. */
export interface LaneSpec {
  key: string;
  target: string | TimelineTarget;
  /** The file (or folder) path in the working copy, when it is one. */
  wcPath?: string;
}

/**
 * The timeline of the history page: which lanes are open (kept per working copy, so a trip to the list
 * and back keeps them) and a request from elsewhere ("在时间线里比较") to start with some files.
 */
export const useTimelineStore = defineStore("timeline", () => {
  const lanes = ref<Record<string, LaneSpec[]>>({});
  const pending = ref<Record<string, string[]>>({});
  /** The history page shows the timeline instead of the list. */
  const on = ref(false);

  function specsOf(wc: string): LaneSpec[] {
    return lanes.value[wc] ?? [];
  }
  function setSpecs(wc: string, list: LaneSpec[]) {
    lanes.value = { ...lanes.value, [wc]: list };
  }
  /** Open the history page in timeline mode with these files (paths relative to the working copy). */
  function compare(wc: string, paths: string[]) {
    pending.value = { ...pending.value, [wc]: paths };
    setSpecs(wc, []);
    on.value = true;
    window.location.hash = "#/history";
  }
  function takePending(wc: string): string[] | null {
    const p = pending.value[wc];
    if (!p) return null;
    const rest = { ...pending.value };
    delete rest[wc];
    pending.value = rest;
    return p;
  }
  return { lanes, on, specsOf, setSpecs, compare, takePending, pending };
});
