import { defineStore } from "pinia";
import { computed, reactive } from "vue";
import { runWithAuth } from "../api/runWithAuth";
import { svnCompare, svnCompareFile, svnLog, toCommandError } from "../api/svn";
import type { CompareFile, CompareSide, SvnLogEntry } from "../api/types";
import { useBranchStore } from "./branch";
import { useWcStore } from "./wc";
import { useWorkspaceStore } from "./workspace";

export interface CmpSide {
  rev: number | "WORKING";
  author: string;
  date: string;
}

/** 比较两个版本（after-commit handoff 4）：左列文件、右侧差异；两个版本之间，或某个版本和工作副本。 */
export const useCompareStore = defineStore("compare", () => {
  const ws = useWorkspaceStore();
  const br = useBranchStore();
  const wc = useWcStore();

  const st = reactive({
    open: false,
    a: null as CmpSide | null,
    b: null as CmpSide | null,
    /** 比较的路径（相对工作副本），"." = 整个工作副本；单文件比较时是那个文件。 */
    target: ".",
    /** 单文件比较：只比这一个文件，范围不能改。 */
    single: false,
    files: [] as CompareFile[],
    phase: "idle" as "idle" | "loading" | "ready" | "error",
    error: "",
    sel: null as string | null,
    middle: [] as SvnLogEntry[],
    middleOpen: false,
    /** 每个文件的 +N −N，读到哪个填哪个。 */
    stats: {} as Record<string, { added: number; removed: number }>,
    /** 两边已经交换过（徽标对调、正负号对调）。 */
    swapped: false,
  });
  const path = computed(() => ws.currentPath ?? "");
  const toWorking = computed(() => st.b?.rev === "WORKING");
  const wcRev = computed(() => wc.snap(path.value)?.revision ?? ws.current?.revision ?? null);
  let seq = 0;

  /** 仓库路径 -> 相对比较路径：`/trunk/src/api/home.ts` -> `src/api/home.ts`。 */
  const rel = (p: string) => {
    const pre = `/${br.cur.full}/`;
    return p.startsWith(pre) ? p.slice(pre.length) : p.replace(/^\/+/, "");
  };
  const under = (file: string) => (st.target === "." || st.single ? file : file === "." ? st.target : `${st.target}/${file}`);
  /** 改名配对（svn log -v 的 copyfrom）：旧名 -> 新名。 */
  const renames = computed(() => {
    const m: Record<string, string> = {};
    for (const e of st.middle) {
      for (const c of e.changed_paths) if (c.action === "A" && c.copyfrom_path) m[rel(c.copyfrom_path)] = rel(c.path);
    }
    return m;
  });
  const renamedFrom = computed(() => Object.fromEntries(Object.entries(renames.value).map(([a, b]) => [b, a])));

  /** 显示用的文件列表：交换后新增 / 删除对调；改名的旧名行标「改名为」。 */
  const shown = computed(() =>
    st.files
      .filter((f) => f.kind === "file" || f.item !== "none")
      .map((f) => {
        const full = under(f.path);
        const item = st.swapped ? (f.item === "added" ? "deleted" : f.item === "deleted" ? "added" : f.item) : f.item;
        return { ...f, full, item, renameTo: item === "deleted" ? renames.value[full] ?? null : null, renameFrom: item === "added" ? renamedFrom.value[full] ?? null : null };
      })
      .filter((f) => f.kind === "file"),
  );
  const totals = computed(() => {
    let added = 0;
    let removed = 0;
    for (const f of shown.value) {
      const s = st.stats[f.path];
      if (!s) continue;
      added += st.swapped ? s.removed : s.added;
      removed += st.swapped ? s.added : s.removed;
    }
    return { added, removed };
  });
  const selFile = computed(() => shown.value.find((f) => f.path === st.sel) ?? null);

  async function open(a: CmpSide, b: CmpSide, o: { file?: string; target?: string } = {}) {
    Object.assign(st, { open: true, a, b, target: o.file ?? o.target ?? ".", single: !!o.file, files: [], phase: "loading", error: "", sel: o.file ?? null, middle: [], middleOpen: false, stats: {}, swapped: false });
    await load();
  }
  function close() {
    st.open = false;
    seq++;
  }
  async function load() {
    const p = path.value;
    const a = st.a;
    const b = st.b;
    if (!p || !a || !b || a.rev === "WORKING") return;
    const my = ++seq;
    st.phase = "loading";
    st.error = "";
    st.files = [];
    st.stats = {};
    try {
      const side: CompareSide = b.rev;
      const r = await runWithAuth((c) => svnCompare(p, a.rev as number, side, st.single || st.target !== "." ? st.target : null, c));
      if (my !== seq) return;
      // 单文件比较：结果里只有那个文件（路径 ".")；列表里仍用文件名显示
      st.files = st.single ? r.files.map((f) => ({ ...f, path: f.path === "." || f.path === "" ? st.target : f.path })) : r.files;
      st.phase = "ready";
      const first = shown.value.find((f) => f.item !== "none") ?? shown.value[0];
      if (!st.sel || !shown.value.some((f) => f.path === st.sel)) st.sel = first?.path ?? null;
      void loadMiddle(my);
      void prefetch(my);
    } catch (e) {
      if (my !== seq) return;
      st.phase = "error";
      st.error = toCommandError(e).message;
    }
  }
  /** A+1..B 之间的提交（中间有 N 次提交）。 */
  async function loadMiddle(my: number) {
    const p = path.value;
    const a = st.a;
    const b = st.b;
    if (!p || !a || !b || typeof a.rev !== "number") return;
    const hi = b.rev === "WORKING" ? wcRev.value ?? a.rev : b.rev;
    if (hi - a.rev < 1) return;
    try {
      const list = await runWithAuth((c) => svnLog(p, { limit: 200, before: hi + 1, target: st.single ? st.target : st.target === "." ? null : st.target }, c));
      if (my !== seq) return;
      st.middle = list.filter((e) => e.revision > (a.rev as number) && e.revision <= hi).sort((x, y) => x.revision - y.revision);
    } catch {
      /* the list of commits in between is a nicety */
    }
  }
  /** 把前 30 个文件的 +N −N 读出来（4 个一批）。 */
  async function prefetch(my: number) {
    const p = path.value;
    const a = st.a;
    const b = st.b;
    if (!p || !a || !b || typeof a.rev !== "number") return;
    const side: CompareSide = b.rev;
    const todo = shown.value.filter((f) => !f.conflicted && !(toWorking.value && f.conflicted)).slice(0, 30).map((f) => f.path);
    for (let i = 0; i < todo.length; i += 4) {
      if (my !== seq) return;
      await Promise.all(
        todo.slice(i, i + 4).map(async (f) => {
          try {
            const d = await runWithAuth((c) => svnCompareFile(p, st.single ? st.target : under(f), a.rev as number, side, c));
            if (my === seq && !d.binary && d.too_large == null) st.stats = { ...st.stats, [f]: { added: d.added, removed: d.removed } };
          } catch {
            /* no numbers for this one */
          }
        }),
      );
    }
  }
  function swap() {
    if (toWorking.value || st.single) return;
    st.swapped = !st.swapped;
    [st.a, st.b] = [st.b, st.a];
  }
  /** 换范围：整个工作副本或某个目录。 */
  function setTarget(t: string) {
    if (st.single || t === st.target) return;
    st.target = t;
    void load();
  }
  /** 有变化的目录（列表里每个文件的上级目录），带文件数。 */
  const dirs = computed(() => {
    const m = new Map<string, number>();
    for (const f of shown.value) {
      const parts = f.full.split("/");
      parts.pop();
      let acc = "";
      for (const seg of parts) {
        acc = acc ? `${acc}/${seg}` : seg;
        m.set(acc, (m.get(acc) ?? 0) + 1);
      }
    }
    return [...m.entries()].map(([dir, n]) => ({ dir, n })).filter((d) => st.target === "." || d.dir.startsWith(`${st.target}/`) || d.dir === st.target).sort((x, y) => x.dir.localeCompare(y.dir)).slice(0, 12);
  });

  return { st, path, toWorking, wcRev, shown, totals, selFile, renames, dirs, under, open, close, load, swap, setTarget };
});
