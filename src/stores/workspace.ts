import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { svnIncomingCount, svnStatus, workspaceAdd, workspaceList, workspaceRemove } from "../api/svn";
import type { SvnStatus, WorkspaceEntry } from "../api/types";
import { useAccessStore } from "./access";
import { useWcStore } from "./wc";

const CURRENT_KEY = "opensvn.currentWc";

export interface WcMeta {
  changed: number;
  commitable: number;
  conflicts: number;
  incoming: number;
  /** Files an update would change (undefined: not known yet, show the version count). */
  incomingFiles?: number;
  /** Files changed on the server and here (update preview); undefined: not known. */
  incomingBoth?: number;
}

const COMMITABLE = new Set(["modified", "added", "deleted", "replaced"]);

export function summarize(list: SvnStatus[]): Pick<WcMeta, "changed" | "commitable" | "conflicts"> {
  let conflicts = 0;
  let commitable = 0;
  for (const s of list) {
    if (s.status === "conflicted" || s.prop_status === "conflicted" || (s.conflict_kinds?.length ?? 0) > 0) conflicts++;
    if (COMMITABLE.has(s.status)) commitable++;
  }
  // A move is a delete plus an add: one row, so one change.
  const merged = list.filter((s) => s.moved_to && s.status_code === "deleted").length;
  return { changed: list.length - merged, commitable, conflicts };
}

export const useWorkspaceStore = defineStore("workspace", () => {
  const list = ref<WorkspaceEntry[]>([]);
  const loaded = ref(false);
  const currentPath = ref<string | null>(localStorage.getItem(CURRENT_KEY));
  const meta = ref<Record<string, WcMeta>>({});

  const current = computed(() => list.value.find((w) => w.path === currentPath.value) ?? null);
  const currentMeta = computed<WcMeta | null>(() => (currentPath.value ? meta.value[currentPath.value] ?? null : null));

  function select(path: string | null) {
    currentPath.value = path;
    if (path) localStorage.setItem(CURRENT_KEY, path);
    else localStorage.removeItem(CURRENT_KEY);
  }

  async function refreshMeta(path: string) {
    const prev = meta.value[path] ?? { changed: 0, commitable: 0, conflicts: 0, incoming: 0 };
    try {
      const st = summarize(await svnStatus(path));
      meta.value[path] = { ...prev, ...st };
    } catch {
      /* broken working copy: shown via entry.error */
    }
    try {
      // Background poll: no auth prompts here (not wrapped in runWithAuth).
      const inc = await svnIncomingCount(path);
      meta.value[path] = { ...(meta.value[path] ?? prev), incoming: inc.count, incomingFiles: inc.files, incomingBoth: inc.both_changed };
    } catch {
      /* offline or auth needed */
    }
  }

  async function load() {
    list.value = await workspaceList();
    loaded.value = true;
    if (!list.value.some((w) => w.path === currentPath.value)) select(list.value[0]?.path ?? null);
    // The cheap format check first: a working copy that needs an upgrade (or a newer svn) gets no svn calls.
    const access = useAccessStore();
    void access.checkAllFormats(list.value.map((w) => w.path)).then(() => {
      for (const w of list.value) if (!w.error && !access.issueOf(w.path)) void refreshMeta(w.path);
    });
  }

  async function add(path: string) {
    const entry = await workspaceAdd(path);
    await load();
    select(entry.path);
    return entry;
  }

  async function remove(path: string) {
    await workspaceRemove(path);
    useWcStore().forget(path);
    await load();
  }

  return { list, loaded, currentPath, current, currentMeta, meta, select, load, add, remove, refreshMeta };
});
