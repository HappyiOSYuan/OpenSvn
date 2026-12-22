// Turns the loaded listings, the open directories and the view options into the flat rows of the table.
import { t } from "../../i18n";
import type { DirItem, SvnStatus } from "../../api/types";
import type { WcFiles } from "../../stores/files";
import { dirKey, isUnversioned, itemChanged, sortItems, type SortKey } from "../../utils/files";

export interface ItemRow {
  t: "item";
  key: string;
  item: DirItem;
  depth: number;
  /** Merged single-child chain: the names above the last one ("main/" of "main/resources"). */
  prefix: string;
  /** The path whose open state the arrow toggles (the head of a merged chain). */
  head: string;
  open: boolean;
  expandable: boolean;
  /** Search results: the directory the item is in. */
  loc?: string;
}
export interface InfoRow {
  t: "loading" | "skeleton" | "error" | "hint";
  key: string;
  depth: number;
  dir: string;
  name?: string;
  message?: string;
  /** Skeleton rows: which of the width presets. */
  n?: number;
}
export type Row = ItemRow | InfoRow;

export interface RowOpts {
  sortKey: SortKey;
  sortDir: "asc" | "desc";
  onlyChanged: boolean;
  showIgnored: boolean;
  query: string;
  /** The change count of a directory from the status list (null: not known, use the backend's number). */
  count: (path: string) => number | null;
}
export interface RowsOut {
  rows: Row[];
  /** Directories that have to be read for the rows to be complete (chains, "only changed"). */
  need: string[];
}

const plainDir = (i: DirItem) =>
  i.kind === "dir" && i.status === "normal" && (i.prop_status === "none" || i.prop_status === "normal") && !i.switched && !i.external && !i.has_props && !i.locked;

export function buildRows(files: WcFiles, o: RowOpts): RowsOut {
  const rows: Row[] = [];
  const need: string[] = [];
  const q = o.query.trim().toLowerCase();

  const changedHere = (it: DirItem) => {
    if (itemChanged(it)) return true;
    if (it.kind === "dir") return (o.count(it.path) ?? it.child_changes ?? 0) > 0;
    return false;
  };

  // ---- search: flat results over everything that is loaded ----
  if (q) {
    const hits: { it: DirItem; dir: string }[] = [];
    for (const [dir, ds] of Object.entries(files.dirs)) {
      for (const it of ds.items) {
        if (it.status === "ignored" && !o.showIgnored) continue;
        if (!it.name.toLowerCase().includes(q)) continue;
        if (o.onlyChanged && !changedHere(it)) continue;
        hits.push({ it, dir });
      }
    }
    const order = new Map(sortItems(hits.map((h) => h.it), o.sortKey, o.sortDir).map((it, i) => [it.path, i]));
    hits.sort((a, b) => (order.get(a.it.path) ?? 0) - (order.get(b.it.path) ?? 0));
    for (const h of hits) {
      rows.push({ t: "item", key: `s:${h.it.path}`, item: h.it, depth: 0, prefix: "", head: h.it.path, open: false, expandable: false, loc: h.dir });
    }
    return { rows, need };
  }

  const walk = (dir: string, depth: number) => {
    const ds = files.dirs[dir];
    if (!ds) {
      need.push(dir);
      rows.push({ t: "loading", key: `ld:${dir}`, depth, dir, name: dir });
      return;
    }
    if (ds.phase === "loading" && ds.items.length === 0) {
      if (dir === "") for (let n = 0; n < 16; n++) rows.push({ t: "skeleton", key: `sk:${n}`, depth, dir, n });
      else {
        rows.push({ t: "loading", key: `ld:${dir}`, depth, dir, name: dir.slice(dir.lastIndexOf("/") + 1) });
        for (let n = 1; n <= 3; n++) rows.push({ t: "skeleton", key: `sk:${dir}:${n}`, depth, dir, n });
      }
      return;
    }
    if (ds.phase === "error" && ds.items.length === 0) {
      rows.push({ t: "error", key: `er:${dir}`, depth, dir, name: dir.slice(dir.lastIndexOf("/") + 1), message: ds.error });
      return;
    }
    let items = ds.items;
    if (!o.showIgnored) items = items.filter((i) => i.status !== "ignored");
    if (o.onlyChanged) items = items.filter(changedHere);
    const sorted = sortItems(items, o.sortKey, o.sortDir);
    if (sorted.length === 0 && dir !== "") {
      rows.push({ t: "hint", key: `em:${dir}`, depth, dir, message: o.onlyChanged ? t("里面没有有改动的项") : t("这个目录是空的") });
      return;
    }
    for (const it of sorted) {
      let tail = it;
      let head = it.path;
      let prefix = "";
      const isDir = it.kind === "dir" && !isUnversioned(it) && it.status !== "missing" && it.status !== "deleted";
      const auto = o.onlyChanged && isDir && (o.count(it.path) ?? it.child_changes ?? 0) > 0;
      const open = isDir && (!!files.open[it.path] || auto);
      if (open && plainDir(it)) {
        // A chain of directories that hold nothing but one plain directory shows as one row.
        for (let guard = 0; guard < 24; guard++) {
          const cur = files.dirs[tail.path];
          if (!cur) {
            need.push(tail.path);
            break;
          }
          if (cur.phase !== "ready") break;
          const vis = cur.items.filter((i) => (o.showIgnored || i.status !== "ignored"));
          const only = vis.length === 1 ? vis[0] : null;
          if (!only || !plainDir(only)) break;
          prefix += `${tail.name}/`;
          tail = only;
        }
      }
      rows.push({
        t: "item",
        key: tail.path,
        item: tail,
        depth,
        prefix,
        head,
        open,
        expandable: isDir && it.status !== "external" ? true : isDir,
      });
      if (open) {
        if (!files.dirs[tail.path]) need.push(tail.path);
        walk(tail.path, depth + 1);
      }
    }
  };
  walk("", 0);
  return { rows, need };
}

/** Per-directory change counts from the status list: every directory above a changed path counts it. */
export function countChanges(list: SvnStatus[] | undefined): { total: Map<string, number>; conf: Map<string, number> } | null {
  if (!list) return null;
  const total = new Map<string, number>();
  const conf = new Map<string, number>();
  for (const s of list) {
    if (s.status === "ignored" || s.status === "external") continue;
    if (s.status === "normal" && s.prop_status !== "modified" && s.prop_status !== "conflicted") continue;
    const isConf = s.status === "conflicted" || s.prop_status === "conflicted" || (s.conflict_kinds?.length ?? 0) > 0;
    let p = s.path === "." ? "" : s.path;
    while (p.includes("/")) {
      p = p.slice(0, p.lastIndexOf("/"));
      total.set(p, (total.get(p) ?? 0) + 1);
      if (isConf) conf.set(p, (conf.get(p) ?? 0) + 1);
    }
  }
  return { total, conf };
}
export { dirKey };
