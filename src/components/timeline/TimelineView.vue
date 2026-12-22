<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, clauses, monthDay, getLang } from "../../i18n";
import {
  ChevronLeft, ChevronRight, FileCode, FileDiff, FileX, Files, Folder, GitCompareArrows, GitFork, Info, List, PencilLine, Plus, Search, X, ZoomIn, ZoomOut, Check,
} from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../../api/runWithAuth";
import { svnRevisionFiles, timeline, toCommandError, wcListDir } from "../../api/svn";
import type { RevisionFile, TimelineLane, TimelinePoint, TimelineTarget } from "../../api/types";
import { DAYS_RANGE, useHistoryStore } from "../../stores/history";
import { useTimelineStore, type LaneSpec } from "../../stores/timeline";
import { useWcStore } from "../../stores/wc";
import { metaKeyName, plain } from "../../utils/extras";
import { splitPath } from "../../utils/wc";
import DiffPanel from "../diff/DiffPanel.vue";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/extras.css";

const props = defineProps<{ path: string }>();
const emit = defineEmits<{
  compare: [a: number, b: number, o: { file?: string }];
  toList: [rev: number];
}>();

const hs = useHistoryStore();
const tls = useTimelineStore();
const wc = useWcStore();
const router = useRouter();

// ---------- model ----------
type Kind = "add" | "mod" | "move" | "copy" | "del" | "local";
interface Pt {
  key: string;
  rev: number;
  t: number;
  author: string;
  msg: string;
  k: Kind;
  path: string;
  old: string | null;
  from: { path: string; rev: number } | null;
}
interface Lane {
  spec: LaneSpec;
  parent?: string;
  hue: number;
  data: TimelineLane | null;
  pts: Pt[];
  busy: boolean;
  more: boolean;
  err: string;
  isDir: boolean;
  anim: "" | "in" | "out";
}
const KIND: Record<TimelinePoint["action"], Kind> = { add: "add", modify: "mod", replace: "mod", rename: "move", copy: "copy", delete: "del" };
const KLAB: Record<Kind, string> = { get add() { return t("新增"); }, get mod() { return t("修改", { ctx: "status" }); }, get move() { return t("改名 / 搬家"); }, get copy() { return t("从别处复制"); }, get del() { return t("删除", { ctx: "status" }); }, get local() { return t("本地改动"); } };
const LEGEND = computed(() => [
  ["add", t("新增"), t("这个路径第一次出现")],
  ["mod", t("修改", { ctx: "status" }), t("改了内容或属性")],
  ["move", t("改名 / 搬家"), t("svn move，泳道上之前的一段标出旧位置")],
  ["copy", t("分支点"), t("从别的路径复制出来（建分支、建标签），来源在时间线上时画一条连线")],
  ["del", t("删除", { ctx: "status" }), t("泳道到这里结束")],
  ["local", t("本地改动"), t("工作副本里还没提交的")],
]);
const HUES = [258, 150, 25, 205, 320, 80, 180, 350];
const lanes = ref<Lane[]>([]);
const open = ref<Set<string>>(new Set());
const loadingFirst = ref(true);
const sel = ref<{ lane: string; key: string } | null>(null);
const pick = ref<{ lane: string; key: string }[]>([]);
const hover = ref<{ lane: string; key: string } | null>(null);
const plotW = ref(700);
const rowsEl = ref<HTMLElement | null>(null);
const small = computed(() => document.querySelector(".app.small") !== null);
const rowH = computed(() => (small.value ? 46 : 58));
const PAGE_LIMIT = 200;

const ptOf = (p: TimelinePoint): Pt => ({ key: `${p.rev}`, rev: p.rev, t: Date.parse(p.date), author: p.author, msg: p.message, k: KIND[p.action] ?? "mod", path: p.path, old: p.old_path, from: p.copy_from });
const hasWcPath = (s: LaneSpec) => s.wcPath !== undefined;
const laneIndex = (key: string) => lanes.value.findIndex((l) => l.spec.key === key);
const laneBy = (key: string) => lanes.value[laneIndex(key)];

/** Uncommitted changes of a working copy path: one dashed point at "now". */
function localPoint(spec: LaneSpec, isDir: boolean): Pt | null {
  if (!hasWcPath(spec)) return null;
  const items = wc.snap(props.path)?.items ?? [];
  const rel = spec.wcPath === "." ? "" : (spec.wcPath ?? "");
  const hit = items.filter((i) => i.status !== "unversioned" && i.status !== "ignored" && (isDir ? rel === "" || i.path === rel || i.path.startsWith(rel + "/") : i.path === rel));
  if (!hit.length) return null;
  return { key: "local", rev: 0, t: Date.now(), author: "", msg: t("{n} 个文件有本地改动，还没提交", { n: hit.length }), k: "local", path: rel, old: null, from: null };
}

function mkLane(spec: LaneSpec, parent?: string): Lane {
  const used = new Set(lanes.value.filter((l) => !l.parent).map((l) => l.hue));
  const hue = parent ? (laneBy(parent)?.hue ?? 258) : (HUES.find((h) => !used.has(h)) ?? HUES[lanes.value.length % HUES.length]);
  return { spec, parent, hue, data: null, pts: [], busy: true, more: false, err: "", isDir: false, anim: "in" };
}
async function fetchLane(l: Lane, more = false) {
  l.busy = true;
  l.err = "";
  const d = l.data;
  const target: string | TimelineTarget = more && d ? plain({ ...(typeof l.spec.target === "string" ? (hasWcPath(l.spec) ? { path: l.spec.target } : { url: l.spec.target }) : l.spec.target), before_path: d.next_path ?? undefined, peg: d.next_peg ?? undefined, root: d.root }) : plain(l.spec.target);
  try {
    const r = await runWithAuth((c) => timeline(props.path, [target], { limit: PAGE_LIMIT, beforeRev: more ? (d?.next_before ?? undefined) : undefined, credentials: c }));
    const got = r.lanes[0];
    if (!got) throw new Error(t("没有读到这条泳道"));
    const add = got.points.map(ptOf);
    const base = more && l.data ? l.pts.filter((p) => p.k !== "local") : [];
    const merged = [...base, ...add];
    l.data = { ...got, points: more && l.data ? [...l.data.points, ...got.points] : got.points };
    l.isDir = got.kind === "dir";
    l.more = got.has_more;
    l.err = got.error ?? "";
    const lp = localPoint(l.spec, l.isDir);
    l.pts = lp ? [lp, ...merged] : merged;
    // keep the "older" cursor of the latest answer
    l.data.next_before = got.next_before;
    l.data.next_path = got.next_path;
    l.data.next_peg = got.next_peg;
  } catch (e) {
    l.err = toCommandError(e).message.split("\n")[0];
  } finally {
    l.busy = false;
  }
}
async function addLane(spec: LaneSpec, parent?: string, at?: number): Promise<Lane> {
  const l = reactive(mkLane(spec, parent)) as Lane;
  if (at === undefined) lanes.value.push(l);
  else lanes.value.splice(at, 0, l);
  void fetchLane(l).then(() => {
    saveSpecs();
    if (!sel.value && !parent) autoSelect();
  });
  window.setTimeout(() => (l.anim = ""), 420);
  return l;
}
function saveSpecs() {
  tls.setSpecs(props.path, lanes.value.filter((l) => !l.parent).map((l) => l.spec));
}
function autoSelect() {
  const l = lanes.value.find((x) => x.pts.length);
  if (!l) return;
  const p = l.pts.find((x) => x.k !== "local") ?? l.pts[0];
  sel.value = { lane: l.spec.key, key: p.key };
}
function removeLane(key: string) {
  const l = laneBy(key);
  if (!l || lanes.value.filter((x) => !x.parent).length < 2) return;
  l.anim = "out";
  window.setTimeout(() => {
    lanes.value = lanes.value.filter((x) => x.spec.key !== key && x.parent !== key);
    open.value.delete(key);
    if (sel.value?.lane === key) {
      sel.value = null;
      autoSelect();
    }
    pick.value = pick.value.filter((p) => p.lane !== key);
    saveSpecs();
  }, document.documentElement.classList.contains("rm") ? 0 : 160);
}
const specFor = (rel: string): LaneSpec => ({ key: `wc:${rel || "."}`, target: rel === "" ? "." : rel, wcPath: rel === "" ? "." : rel });
const specForUrl = (url: string): LaneSpec => ({ key: `url:${url}`, target: { url }, wcPath: undefined });

async function expand(key: string) {
  const l = laneBy(key);
  if (!l || !l.isDir || !hasWcPath(l.spec)) return;
  if (open.value.has(key)) {
    open.value.delete(key);
    for (const k of lanes.value.filter((x) => x.parent === key)) k.anim = "out";
    window.setTimeout(() => (lanes.value = lanes.value.filter((x) => x.parent !== key)), 160);
    return;
  }
  open.value.add(key);
  try {
    const rel = l.spec.wcPath === "." ? "" : (l.spec.wcPath ?? "");
    const items = await wcListDir(props.path, rel);
    const files = items.filter((i) => i.kind === "file" && i.status !== "unversioned" && i.status !== "ignored").slice(0, 12);
    let at = laneIndex(key) + 1;
    for (const f of files) {
      if (lanes.value.some((x) => x.spec.key === `wc:${f.path}`)) continue;
      await addLane(specFor(f.path), key, at++);
    }
  } catch {
    open.value.delete(key);
  }
}

// ---------- time ----------
const DAY = 86_400_000;
const now = ref(Date.now());
const zoomRange = ref<[number, number] | null>(null);
const allPts = computed(() => visible.value.flatMap((l) => l.pts.filter((p) => p.k !== "local").map((p) => p.t)));
const range = computed<[number, number]>(() => {
  if (zoomRange.value) return zoomRange.value;
  const n = now.value;
  const d = hs.days;
  if (d > 0) return [n - d * DAY, n + (d * DAY) / 18];
  if (d === DAYS_RANGE) {
    const lo = hs.from ? Date.parse(hs.from) : (allPts.value.length ? Math.min(...allPts.value) : n - 30 * DAY);
    const hi = hs.to ? Date.parse(hs.to) + DAY : n;
    return [lo, hi + (hi - lo) * 0.04];
  }
  const lo = allPts.value.length ? Math.min(...allPts.value) : n - 30 * DAY;
  const span = Math.max(n - lo, DAY);
  return [lo - span * 0.04, n + span * 0.075];
});
const xOf = (t: number) => ((t - range.value[0]) / (range.value[1] - range.value[0])) * 100;
const dayTxt = (ms: number) => {
  const d = new Date(ms);
  const n = new Date();
  const k = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((k(n) - k(d)) / DAY);
  if (diff === 0) return t("今天");
  if (diff === 1) return t("昨天");
  return monthDay(d, n);
};
const hm = (t: number) => `${String(new Date(t).getHours()).padStart(2, "0")}:${String(new Date(t).getMinutes()).padStart(2, "0")}`;
/** 3月 / Mar on the time axis. */
const monthTick = (d: Date) => (getLang() === "en" ? d.toLocaleString("en-US", { month: "short" }) : t("{n}月", { n: d.getMonth() + 1 }));
const ticks = computed(() => {
  const [lo, hi] = range.value;
  const span = (hi - lo) / DAY;
  const out: { t: number; l: string; maj: boolean }[] = [];
  const d0 = new Date(lo);
  if (span > 400) {
    for (let y = d0.getFullYear(); y <= new Date(hi).getFullYear(); y++) for (const m of [0, 3, 6, 9]) {
      const ms = new Date(y, m, 1).getTime();
      if (ms > lo && ms < hi) out.push({ t: ms, l: m === 0 ? t("{y}年", { y }) : monthTick(new Date(y, m, 1)), maj: m === 0 });
    }
  } else if (span > 50) {
    const c = new Date(d0.getFullYear(), d0.getMonth() + 1, 1);
    while (c.getTime() < hi) {
      out.push({ t: c.getTime(), l: monthTick(c), maj: true });
      c.setMonth(c.getMonth() + 1);
    }
  } else if (span > 6) {
    const c = new Date(d0.getFullYear(), d0.getMonth(), d0.getDate());
    c.setDate(c.getDate() + ((8 - c.getDay()) % 7 || 7));
    while (c.getTime() < hi) {
      out.push({ t: c.getTime(), l: monthDay(c), maj: c.getDate() <= 7 });
      c.setDate(c.getDate() + 7);
    }
  } else {
    const c = new Date(d0.getFullYear(), d0.getMonth(), d0.getDate() + 1);
    while (c.getTime() < hi) {
      out.push({ t: c.getTime(), l: monthDay(c), maj: false });
      c.setDate(c.getDate() + 1);
    }
  }
  return out;
});
const visible = computed(() => lanes.value);

// ---------- filters ----------
const q = computed(() => hs.search.trim().toLowerCase());
const matches = (p: Pt) => (!hs.author || p.author === hs.author) && (!q.value || p.msg.toLowerCase().includes(q.value) || String(p.rev).includes(q.value));

// ---------- drawing ----------
interface Group { x: number; pts: Pt[] }
function groupsOf(l: Lane): Group[] {
  const thr = (14 / Math.max(plotW.value, 200)) * 100;
  const out: Group[] = [];
  const list = l.pts.filter((p) => xOf(p.t) >= -0.5);
  // oldest first so a cluster grows rightwards
  for (const p of [...list].reverse()) {
    const x = xOf(p.t);
    const g = out[out.length - 1];
    const keep = isSel(l, p) || isPicked(l, p);
    if (g && x - g.x < thr && p.k === "mod" && g.pts[0].k === "mod" && !keep && !g.pts.some((q2) => isSel(l, q2) || isPicked(l, q2))) {
      g.pts.push(p);
    } else out.push({ x, pts: [p] });
  }
  return out;
}
const isSel = (l: Lane, p: Pt) => sel.value?.lane === l.spec.key && sel.value.key === p.key;
const isPicked = (l: Lane, p: Pt) => pick.value.some((x) => x.lane === l.spec.key && x.key === p.key);
const earlier = (l: Lane) => l.pts.filter((p) => xOf(p.t) < -0.5).length;
const lineOf = (l: Lane) => {
  const real = l.pts.filter((p) => p.k !== "local");
  if (!real.length) return { xs: 0, xe: 0, mv: null as Pt | null };
  const first = real[real.length - 1];
  const last = real[0];
  const del = last.k === "del";
  const xs = Math.max(0, xOf(first.t));
  const xe = del ? xOf(last.t) : Math.min(100, xOf(now.value));
  const mv = real.find((p) => p.k === "move") ?? null;
  return { xs, xe, mv };
};
const isGone = (l: Lane) => l.pts.find((p) => p.k !== "local")?.k === "del";
const folder = (path: string) => splitPath(path).dir.replace(/\/$/, "").split("/").pop() ?? "";
const chipOf = (p: Pt): string => {
  if (p.k === "add") return t("新增");
  if (p.k === "del") return t("删除", { ctx: "status" });
  if (p.k === "local") return t("本地改动");
  if (p.k === "move") return p.old ? t("从 {n}/ 搬进 {n2}/", { n: folder(p.old), n2: folder(p.path) }) : t("改名");
  if (p.k === "copy") return p.from ? t("从 {dir} 复制", { dir: `${p.from.path.split("/").filter(Boolean)[0] ?? ""}${small.value ? "" : `@r${p.from.rev}`}` }) : t("复制");
  return "";
};
const linkedTo = (l: Lane, p: Pt) => p.k === "copy" && !!sourceOf(l, p);
function sourceOf(l: Lane, p: Pt): { lane: number; pt: Pt } | null {
  if (!p.from) return null;
  for (let i = 0; i < visible.value.length; i++) {
    const o = visible.value[i];
    if (o === l || !o.data) continue;
    const hit = o.pts.find((q2) => q2.rev === p.from!.rev && q2.k !== "local");
    if (hit && (o.data.repo_path === p.from.path || p.from.path.startsWith(o.data.repo_path) || o.data.repo_path.startsWith(p.from.path) || o.pts.some((q3) => q3.path === p.from!.path))) return { lane: i, pt: hit };
  }
  return null;
}
const connectors = computed(() => {
  const out: string[] = [];
  const H = visible.value.length * rowH.value;
  visible.value.forEach((l, i) => {
    for (const p of l.pts) {
      if (p.k !== "copy") continue;
      const s = sourceOf(l, p);
      if (!s) continue;
      const x1 = xOf(s.pt.t) * 10;
      const y1 = s.lane * rowH.value + rowH.value / 2;
      const x2 = xOf(p.t) * 10;
      const y2 = i * rowH.value + rowH.value / 2;
      const my = (y1 + y2) / 2;
      out.push(`M${x1} ${y1} C${x1} ${my} ${x2} ${my} ${x2} ${y2}`);
    }
  });
  return { H, d: out };
});
const hueStyle = (l: Lane) => ({ "--lh": String(l.hue), height: `${rowH.value}px` });
const tipOf = computed(() => {
  const h = hover.value;
  if (!h) return null;
  const i = laneIndex(h.lane);
  const l = lanes.value[i];
  const p = l?.pts.find((x) => x.key === h.key);
  if (!l || !p) return null;
  const x = xOf(p.t);
  return { l, p, x, top: i * rowH.value + rowH.value / 2 + 34, ax: x > 70 ? "calc(-100% + 22px)" : "-22px" };
});
const authHue = (a: string) => {
  let h = 0;
  for (const c of a) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
};

// ---------- selection ----------
const mod = metaKeyName();
function onPoint(e: MouseEvent, l: Lane, p: Pt) {
  const cur = { lane: l.spec.key, key: p.key };
  if ((e.metaKey || e.ctrlKey) && p.k !== "local") {
    let list = pick.value.some((x) => x.lane === cur.lane && x.key === cur.key) ? pick.value.filter((x) => !(x.lane === cur.lane && x.key === cur.key)) : [...pick.value, cur];
    if (sel.value && !list.some((x) => x.lane === sel.value!.lane && x.key === sel.value!.key) && list.length < 2) list = [sel.value, ...list];
    pick.value = list.slice(-2);
    return;
  }
  sel.value = cur;
  pick.value = [];
  hover.value = null;
  fileIdx.value = 0;
  swapN.value++;
  void loadFiles();
}
const selLane = computed(() => (sel.value ? laneBy(sel.value.lane) : undefined));
const selPt = computed(() => selLane.value?.pts.find((p) => p.key === sel.value?.key));
const bothPick = computed(() => {
  if (pick.value.length !== 2) return null;
  const [a, b] = pick.value;
  const la = laneBy(a.lane);
  const lb = laneBy(b.lane);
  const pa = la?.pts.find((p) => p.key === a.key);
  const pb = lb?.pts.find((p) => p.key === b.key);
  if (!la || !pa || !pb) return null;
  const [lo, hi] = pa.rev <= pb.rev ? [pa, pb] : [pb, pa];
  const between = la.pts.filter((p) => p.rev >= lo.rev && p.rev <= hi.rev && p.k !== "local").slice().reverse();
  return { lo, hi, lane: la, between };
});
function doCompare() {
  const b = bothPick.value;
  if (!b) return;
  const spec = b.lane.spec;
  emit("compare", b.lo.rev, b.hi.rev, b.lane.isDir || !hasWcPath(spec) ? {} : { file: String(spec.wcPath) });
  pick.value = [];
}
const flagX = computed(() => (selPt.value ? xOf(selPt.value.t) : null));
const nowX = computed(() => xOf(now.value));
const swapN = ref(0);

// ---------- detail ----------
const files = ref<{ action: string; path: string }[]>([]);
const filesBusy = ref(false);
const fileIdx = ref(0);
async function loadFiles() {
  const l = selLane.value;
  const p = selPt.value;
  files.value = [];
  if (!l || !p) return;
  if (p.k === "local") {
    const rel = l.spec.wcPath === "." ? "" : (l.spec.wcPath ?? "");
    files.value = (wc.snap(props.path)?.items ?? []).filter((i) => i.status !== "unversioned" && i.status !== "ignored" && (l.isDir ? rel === "" || i.path.startsWith(rel + "/") || i.path === rel : i.path === rel)).map((i) => ({ action: i.status_code === "deleted" ? "D" : i.status_code === "added" ? "A" : "M", path: i.path }));
    return;
  }
  if (!l.isDir || !l.data) {
    files.value = [{ action: p.k === "add" ? "A" : p.k === "del" ? "D" : "M", path: p.path.replace(/^\//, "") }];
    return;
  }
  filesBusy.value = true;
  const my = sel.value;
  try {
    const list: RevisionFile[] = await runWithAuth((c) => svnRevisionFiles(props.path, p.rev, c, l.data!.root));
    if (my !== sel.value) return;
    const base = p.path.replace(/^\//, "");
    files.value = list.filter((f) => f.kind !== "dir" && (f.path.startsWith(base + "/") || f.path === base)).map((f) => ({ action: f.action, path: f.path }));
  } catch {
    files.value = [];
  } finally {
    filesBusy.value = false;
  }
}
const curFile = computed(() => files.value[Math.min(fileIdx.value, files.value.length - 1)]);
const badge = (a: string) => (a === "D" ? "X" : a === "?" ? "U" : a);
const diffWc = computed(() => selPt.value?.k === "local");

async function addSource() {
  const p = selPt.value;
  const l = selLane.value;
  if (!p?.from || !l?.data) return;
  const url = `${l.data.root.replace(/\/+$/, "")}${p.from.path.startsWith("/") ? "" : "/"}${p.from.path}`;
  if (!lanes.value.some((x) => x.spec.key === `url:${url}`)) await addLane(specForUrl(url));
}
function toList() {
  const p = selPt.value;
  if (p && p.rev) emit("toList", p.rev);
}

// ---------- add menu / legend / zoom ----------
const addOpen = ref(false);
const legendOpen = ref(false);
const addQ = ref("");
const addErr = ref("");
const addBusy = ref(false);
const dirs = ref<string[]>([]);
async function openAdd() {
  addOpen.value = !addOpen.value;
  legendOpen.value = false;
  addErr.value = "";
  addQ.value = "";
  if (addOpen.value) {
    try {
      dirs.value = (await wcListDir(props.path, "")).filter((i) => i.kind === "dir" && i.status !== "unversioned" && i.status !== "ignored" && !i.name.startsWith(".")).map((i) => i.path).slice(0, 6);
    } catch {
      dirs.value = [];
    }
  }
}
const changed = computed(() => (wc.snap(props.path)?.items ?? []).filter((i) => i.status !== "unversioned" && i.status !== "ignored" && i.kind !== "dir").map((i) => i.path).slice(0, 5));
async function addRel(rel: string) {
  if (lanes.value.some((l) => l.spec.key === `wc:${rel || "."}`)) return;
  addOpen.value = false;
  await addLane(specFor(rel));
}
async function addTyped() {
  const v = addQ.value.trim();
  if (!v) return;
  addBusy.value = true;
  addErr.value = "";
  try {
    const isUrl = /^(https?|svn|svn\+ssh|file):\/\//i.test(v);
    const spec = isUrl ? specForUrl(v) : specFor(v.replace(/^\/+|\/+$/g, ""));
    if (lanes.value.some((l) => l.spec.key === spec.key)) {
      addOpen.value = false;
      return;
    }
    const l = await addLane(spec);
    await waitBusy(l);
    if (l.err && !l.pts.length) {
      lanes.value = lanes.value.filter((x) => x !== l);
      addErr.value = l.err;
    } else addOpen.value = false;
  } finally {
    addBusy.value = false;
  }
}
const waitBusy = async (l: Lane) => {
  while (l.busy) await new Promise((r) => setTimeout(r, 40));
};
function zoom(d: "in" | "out" | "fit") {
  if (d === "fit") return void (zoomRange.value = null);
  const [lo, hi] = range.value;
  const c = sel.value && selPt.value ? selPt.value.t : (lo + hi) / 2;
  const half = (hi - lo) / 2;
  const k = d === "in" ? 0.5 : 2;
  const nh = Math.max(half * k, DAY / 2);
  zoomRange.value = d === "out" && nh > (now.value - Math.min(...allPts.value, now.value)) * 1.2 ? null : [c - nh, c + nh];
}
function zoomCluster(g: Group) {
  const ts = g.pts.map((p) => p.t);
  const lo = Math.min(...ts);
  const hi = Math.max(...ts);
  const pad = Math.max((hi - lo) * 0.6, DAY / 2);
  zoomRange.value = [lo - pad, hi + pad];
}
function onWheel(e: WheelEvent) {
  if (!(e.metaKey || e.ctrlKey)) return;
  e.preventDefault();
  zoom(e.deltaY < 0 ? "in" : "out");
}
function addClose(e: MouseEvent) {
  const t = e.target as HTMLElement;
  if (!t.closest(".tl-addwrap")) addOpen.value = false;
  if (!t.closest(".tl-lgwrap")) legendOpen.value = false;
}

// ---------- lifecycle ----------
let ro: ResizeObserver | null = null;
async function init() {
  loadingFirst.value = true;
  now.value = Date.now();
  const seed = tls.takePending(props.path);
  const saved = tls.specsOf(props.path);
  const specs: LaneSpec[] = seed ? seed.map((p) => specFor(p)) : saved.length ? saved : [specFor("")];
  lanes.value = [];
  for (const s of specs) await addLane(s);
  loadingFirst.value = false;
}
onMounted(() => {
  void init();
  document.addEventListener("mousedown", addClose, true);
  ro = new ResizeObserver(() => (plotW.value = rowsEl.value?.clientWidth ?? 700));
  watch(rowsEl, (el) => {
    ro?.disconnect();
    if (el) {
      ro?.observe(el);
      plotW.value = el.clientWidth;
    }
  }, { immediate: true, flush: "post" });
});
onBeforeUnmount(() => {
  ro?.disconnect();
  document.removeEventListener("mousedown", addClose, true);
});
watch(() => props.path, () => void init());
watch(() => [sel.value?.lane, sel.value?.key], () => void loadFiles());
// the time filter changed: show the whole range again
watch(() => [hs.days, hs.from, hs.to], () => (zoomRange.value = null));
const empty = computed(() => !loadingFirst.value && visible.value.length > 0 && visible.value.every((l) => !l.busy && !l.pts.length));
const laneCount = computed(() => visible.value.filter((l) => !l.parent).length);
const goWork = () => void router.push("/workspace");
</script>

<template>
  <section class="paper tl" :class="{ loading: loadingFirst }" :aria-label="t('时间线')">
    <div class="tl-top">
      <div class="tl-labs">
        <div class="tl-lh">
          {{ laneCount > 1 ? t("{laneCount} 条泳道", { laneCount }) : t("泳道") }}<span class="sp"></span>
          <span class="tl-lgwrap menu-btn">
            <button type="button" class="tl-legend-btn" :title="t('图例')" :aria-label="t('图例')" @click="legendOpen = !legendOpen; addOpen = false"><Info class="ic" /></button>
            <Transition name="pop">
              <div v-if="legendOpen" class="menu-pop left tl-lgd" style="width: 360px">
                <div class="m-h">{{ t('图例') }}</div>
                <div v-for="r in LEGEND" :key="r[0]" class="r">
                  <span :class="['tl-pt', `k-${r[0]}`, 'demo']" style="--lh: 258"><i></i></span><b>{{ r[1] }}</b><span>{{ r[2] }}</span>
                </div>
                <div class="r"><span class="tl-cl demo" style="--lh: 258">5</span><b>{{ t('挤在一起的提交') }}</b><span>{{ t('点一下放大') }}</span></div>
              </div>
            </Transition>
          </span>
        </div>
        <div class="tl-labs-in">
          <template v-if="loadingFirst">
            <div v-for="n in 2" :key="n" class="tl-lab" :style="{ height: rowH + 'px' }"><Skeleton shape="sq" :w="26" :h="26" /><div class="t"><Skeleton :w="110" :h="11" /><Skeleton :w="150" :h="9" style="margin-top: 6px" /></div></div>
          </template>
          <div v-for="l in visible" :key="l.spec.key" :class="['tl-lab', { kid: !!l.parent, in: l.anim === 'in', out: l.anim === 'out' }]" :style="hueStyle(l)">
            <template v-if="!l.parent">
              <button v-if="l.isDir && hasWcPath(l.spec)" type="button" :class="['tl-tw', { open: open.has(l.spec.key) }]" :title="open.has(l.spec.key) ? t('收起') : t('展开里面的文件')" :aria-expanded="open.has(l.spec.key)" @click="expand(l.spec.key)"><ChevronRight class="ic" /></button>
              <span v-else class="tl-tw none"></span>
            </template>
            <span class="tl-ti"><component :is="l.isDir ? Folder : FileCode" class="ic" /></span>
            <div class="t">
              <div class="n"><span>{{ l.data?.name ?? l.spec.key.replace(/^(wc|url):/, "").split("/").pop() }}</span><span v-if="isGone(l)" class="tag neu sm">{{ t('已删除') }}</span></div>
              <div class="p mono" :title="l.data?.repo_path">&lrm;{{ l.data ? l.data.repo_path.replace(/\/[^/]*$/, "") || "/" : "" }}&lrm;</div>
            </div>
            <span class="tl-n">{{ l.pts.filter((p) => p.k !== "local").length }}{{ l.more ? "+" : "" }}</span>
            <Btn v-if="!l.parent && laneCount > 1" size="xs" variant="ghost" icon class="tl-rm" :title="t('从时间线里拿掉')" :aria-label="t('从时间线里拿掉')" @click="removeLane(l.spec.key)"><X class="ic" /></Btn>
          </div>
        </div>
        <span class="tl-addwrap menu-btn" style="align-self: flex-start">
          <Btn size="xs" variant="out" class="tl-add" @click="openAdd"><Plus class="ic sm" />{{ t('添加文件或目录') }}</Btn>
          <Transition name="pop">
            <div v-if="addOpen" class="menu-pop left tl-addm" role="dialog" :aria-label="t('添加到时间线')">
              <label class="field-in filled"><Search class="ic" /><input v-model="addQ" :placeholder="t('文件或目录的路径，也可以是仓库地址')" @keydown.enter.prevent="addTyped" /></label>
              <div v-if="addErr" class="tl-err">{{ addErr }}</div>
              <button v-if="addQ.trim()" type="button" class="side-menu-item" :disabled="addBusy" @click="addTyped"><Plus class="ic" /><span class="m-t"><span class="mono">{{ addQ.trim() }}</span><span class="m-s">{{ t('添加这条路径') }}</span></span></button>
              <template v-else>
                <div class="m-h">{{ t('这个工作副本里') }}</div>
                <button type="button" class="side-menu-item" @click="addRel('')"><Folder class="ic" /><span class="m-t"><span class="mono">./</span><span class="m-s">{{ t('工作副本根目录') }}</span></span><Check v-if="lanes.some((l) => l.spec.key === 'wc:.')" class="ic sm" /></button>
                <button v-for="d in dirs" :key="d" type="button" class="side-menu-item" @click="addRel(d)"><Folder class="ic" /><span class="m-t"><span class="mono">{{ d }}/</span><span class="m-s">{{ t('目录，展开能看到里面的文件') }}</span></span><Check v-if="lanes.some((l) => l.spec.key === `wc:${d}`)" class="ic sm" /></button>
                <template v-if="changed.length">
                  <div class="m-sep"></div>
                  <div class="m-h">{{ t('有改动的文件') }}</div>
                  <button v-for="f in changed" :key="f" type="button" class="side-menu-item" @click="addRel(f)"><FileCode class="ic" /><span class="m-t"><span class="mono">{{ splitPath(f).name }}</span><span class="m-s">{{ f }}</span></span><Check v-if="lanes.some((l) => l.spec.key === `wc:${f}`)" class="ic sm" /></button>
                </template>
              </template>
              <div class="tl-addf"><Info class="ic" /><span>{{ t('也可以在工作区或全部文件里多选几个文件，右键「在时间线里比较」。') }}</span></div>
            </div>
          </Transition>
        </span>
      </div>

      <div class="tl-plot" @wheel="onWheel">
        <div class="tl-axis">
          <span v-for="t in ticks" :key="t.t" :class="['tk', { maj: t.maj }]" :style="{ left: xOf(t.t) + '%' }">{{ t.l }}</span>
          <span v-if="!(flagX !== null && Math.abs(flagX - nowX) < 8) && nowX < 104" class="tk now" :style="{ left: nowX + '%' }">{{ t('今天') }}</span>
          <span v-if="selPt && flagX !== null && flagX > -2 && flagX < 102" class="tl-flag" :style="{ left: flagX + '%' }">{{ selPt.rev ? `r${selPt.rev}` : t("本地") }}<small>{{ dayTxt(selPt.t) }}</small></span>
        </div>
        <div class="tl-rows-w">
          <div ref="rowsEl" class="tl-rows">
            <div class="tl-gl">
              <i v-for="t in ticks" :key="t.t" :class="{ maj: t.maj }" :style="{ left: xOf(t.t) + '%' }"></i>
              <i class="now" :style="{ left: nowX + '%' }"></i>
              <i v-if="selPt && flagX !== null && selLane" class="sel" :style="{ left: flagX + '%', '--lh': String(selLane.hue) }"></i>
            </div>
            <svg v-if="connectors.d.length" class="tl-con" :viewBox="`0 0 1000 ${connectors.H}`" preserveAspectRatio="none" aria-hidden="true"><path v-for="(d, i) in connectors.d" :key="i" :d="d" style="--lh: 258" /></svg>
            <template v-if="loadingFirst">
              <div v-for="n in 2" :key="n" class="tl-lane sk-lane" :style="{ height: rowH + 'px' }"><i class="tl-ln" style="left: 6%; width: 88%"></i><Skeleton v-for="x in [12, 30, 47, 66, 80]" :key="x" shape="pill" :w="11" :h="11" class="tl-skd" :style="{ left: x + n * 3 + '%' }" /></div>
            </template>
            <div v-for="l in visible" :key="l.spec.key" :class="['tl-lane', { kid: !!l.parent, gone: isGone(l), in: l.anim === 'in', out: l.anim === 'out' }]" :style="hueStyle(l)">
              <template v-if="l.pts.length">
                <template v-if="lineOf(l).mv">
                  <i class="tl-ln old" :style="{ left: lineOf(l).xs + '%', width: Math.max(0, xOf(lineOf(l).mv!.t) - lineOf(l).xs) + '%' }"></i>
                  <i class="tl-ln" :style="{ left: xOf(lineOf(l).mv!.t) + '%', width: Math.max(0, lineOf(l).xe - xOf(lineOf(l).mv!.t)) + '%' }"></i>
                  <span class="tl-oldp mono" :style="{ left: lineOf(l).xs + 0.6 + '%', maxWidth: Math.max(4, xOf(lineOf(l).mv!.t) - lineOf(l).xs - 2) + '%' }" :title="t('r{rev} 之前的位置', { rev: lineOf(l).mv!.rev })">{{ lineOf(l).mv!.old }}</span>
                </template>
                <i v-else class="tl-ln" :style="{ left: lineOf(l).xs + '%', width: Math.max(0, lineOf(l).xe - lineOf(l).xs) + '%' }"></i>
                <button v-if="earlier(l)" type="button" class="tl-early" :title="t('时间范围外还有更早的提交')" @click="zoom('fit'); hs.days = 0"><ChevronLeft class="ic" />{{ t('更早 {n} 次', { n: earlier(l) }) }}</button>
                <template v-for="(g, gi) in groupsOf(l)" :key="gi">
                  <button v-if="g.pts.length > 2" type="button" class="tl-cl" :style="{ left: g.x + '%' }" :title="t('{n} 次提交：r{rev} 到 r{rev2}，点一下放大', { n: g.pts.length, rev: g.pts[g.pts.length - 1].rev, rev2: g.pts[0].rev })" @click="zoomCluster(g)">{{ g.pts.length }}</button>
                  <button
                    v-for="(p, pi) in g.pts.length > 2 ? [] : g.pts"
                    v-else
                    :key="p.key"
                    type="button"
                    :class="['tl-pt', `k-${p.k}`, { on: isSel(l, p), pk: isPicked(l, p), hv: hover?.lane === l.spec.key && hover.key === p.key, dim: !matches(p) }]"
                    :style="{ left: g.x + '%', '--i': pi }"
                    :aria-label="clauses([p.rev ? 'r' + p.rev : t('本地改动'), KLAB[p.k], p.author ?? ''].filter(Boolean))"
                    @click="onPoint($event, l, p)"
                    @mouseenter="hover = { lane: l.spec.key, key: p.key }"
                    @mouseleave="hover = null"
                    @focus="hover = { lane: l.spec.key, key: p.key }"
                    @blur="hover = null"
                  >
                    <i></i>
                    <span v-if="chipOf(p) && !linkedTo(l, p)" :class="['tl-chip', p.k, { r: g.x > 80, below: p.k === 'local' }]"><PencilLine v-if="p.k === 'move'" class="ic" /><GitFork v-else-if="p.k === 'copy'" class="ic" /><X v-else-if="p.k === 'del'" class="ic" />{{ chipOf(p) }}</span>
                  </button>
                </template>
              </template>
              <template v-else-if="l.busy"><i class="tl-ln" style="left: 6%; width: 88%; opacity: 0.4"></i></template>
              <div v-else-if="l.err" class="tl-note" style="margin: 12px 0 0">{{ l.err }}</div>
              <button v-if="l.more && !l.busy && !l.parent" type="button" class="tl-early" style="left: -16px; top: calc(50% + 12px)" @click="fetchLane(l, true)">{{ t('读更早的 {PAGE_LIMIT} 次', { PAGE_LIMIT }) }}</button>
            </div>
            <div v-if="tipOf" class="tl-tip" :style="{ left: tipOf.x + '%', top: tipOf.top + 'px', '--ax': tipOf.ax }">
              <div class="h"><span class="mono r">{{ tipOf.p.rev ? `r${tipOf.p.rev}` : t("工作副本") }}</span><span :class="['k', `k-${tipOf.p.k}`]">{{ KLAB[tipOf.p.k] }}</span></div>
              <div class="m">{{ tipOf.p.msg }}</div>
              <div v-if="tipOf.p.author" class="w"><span class="tl-av" :style="{ background: `oklch(var(--tl-av-l, 0.58) 0.12 ${authHue(tipOf.p.author)})` }">{{ tipOf.p.author[0] }}</span>{{ tipOf.p.author }}<span>{{ dayTxt(tipOf.p.t) }} {{ hm(tipOf.p.t) }}</span></div>
              <div v-if="tipOf.p.k === 'move' && tipOf.p.old" class="x mono"><PencilLine class="ic" /><span>{{ t('从 {old}', { old: tipOf.p.old }) }}</span></div>
              <div v-else-if="tipOf.p.k === 'copy' && tipOf.p.from" class="x mono"><GitFork class="ic" /><span>{{ t('从 {path}@{rev}', { path: tipOf.p.from.path, rev: tipOf.p.from.rev }) }}</span></div>
            </div>
          </div>
        </div>
        <div class="tl-ctl">
          <span class="tl-key"><i class="k-add"></i>{{ t('新增') }}<i class="k-mod"></i>{{ t('修改', { ctx: 'status' }) }}<i class="k-move"></i>{{ t('改名') }}<i class="k-copy"></i>{{ t('分支点') }}<i class="k-del"></i>{{ t('删除', { ctx: 'status' }) }}</span>
          <span class="sp"></span>
          <div class="ix-zoom" role="group" :aria-label="t('缩放')">
            <Btn size="xs" variant="ghost" icon :title="t('缩小（{mod} 滚轮）', { mod })" :aria-label="t('缩小')" @click="zoom('out')"><ZoomOut class="ic" /></Btn>
            <button type="button" class="ix-zv" :title="t('能看到全部提交')" @click="zoom('fit')">{{ zoomRange ? t("放大中") : t("适合") }}</button>
            <Btn size="xs" variant="ghost" icon :title="t('放大')" :aria-label="t('放大')" @click="zoom('in')"><ZoomIn class="ic" /></Btn>
          </div>
        </div>
      </div>
    </div>

    <!-- 下面：选中的一次提交 -->
    <div v-if="loadingFirst" class="tl-det"><div class="det-h"><Skeleton :w="60" :h="16" /><Skeleton w="60%" :h="12" style="margin-top: 10px; display: block" /></div></div>
    <div v-else-if="empty" class="tl-empty"><div><h4>{{ t('这些路径没有提交') }}</h4><p>{{ t('路径可能还没提交过，或者不在版本库里。可以在左边添加别的文件或目录。') }}</p></div></div>
    <div v-else-if="bothPick" class="tl-det pickd">
      <div class="ctx-bar tl-pk">
        <span><T k="已选 {a} 和 {b}，中间隔了 {n} 次提交" :params="{ n: Math.max(0, bothPick.between.length - 2) }"><template #a><b class="mono">r{{ bothPick.lo.rev }}</b></template><template #b><b class="mono">r{{ bothPick.hi.rev }}</b></template></T></span>
        <span class="grow"></span>
        <Btn size="xs" @click="doCompare"><GitCompareArrows class="ic sm" />{{ t('比较这两个版本') }}</Btn>
        <Btn size="xs" variant="ghost" icon :title="t('取消选择')" :aria-label="t('取消选择')" @click="pick = []"><X class="ic" /></Btn>
      </div>
      <div class="tl-pkl">
        <div class="tl-pkh">{{ t('这条泳道上，两点之间的提交') }}</div>
        <div v-for="p in bothPick.between" :key="p.key" :class="['tl-pkr', { end: p.rev === bothPick.lo.rev || p.rev === bothPick.hi.rev }]"><span :class="['k-dot', `k-${p.k}`]"></span><span class="r">r{{ p.rev }}</span><span class="m">{{ p.msg }}</span><span class="w">{{ p.author }}</span><span class="d">{{ dayTxt(p.t) }}</span></div>
        <p class="tl-pkf"><Info class="ic" />{{ t('比较会打开现有的比较页，范围是 r{rev}:{rev2}。按住 {mod} 点第三个点会替换较早选的那个。', { rev: bothPick.lo.rev, rev2: bothPick.hi.rev, mod }) }}</p>
      </div>
    </div>
    <div v-else-if="selPt" :key="swapN" class="tl-det swap">
      <div class="det-h">
        <div class="tl-dh">
          <span class="r">{{ selPt.rev ? `r${selPt.rev}` : t("本地改动") }}</span><span :class="['k', `k-${selPt.k}`]">{{ KLAB[selPt.k] }}</span>
          <template v-if="selPt.author"><span class="tl-av" :style="{ background: `oklch(var(--tl-av-l, 0.58) 0.12 ${authHue(selPt.author)})` }">{{ selPt.author[0] }}</span><span class="w">{{ selPt.author }}</span></template>
          <span class="muted">{{ dayTxt(selPt.t) }} {{ hm(selPt.t) }}</span>
          <span style="flex: 1"></span>
          <Btn v-if="selPt.rev" size="sm" variant="out" :title="t('在列表视图里看这次提交')" @click="toList"><List class="ic sm" />{{ t('在列表里看') }}</Btn>
          <Btn v-else size="sm" variant="out" @click="goWork"><Files class="ic sm" />{{ t('去工作区') }}</Btn>
        </div>
        <div class="msgt">{{ selPt.msg }}</div>
      </div>
      <div class="tl-db">
        <div class="tl-files">
          <div v-if="filesBusy" style="padding: 8px 10px"><Skeleton w="80%" :h="12" /></div>
          <button v-for="(f, i) in files" :key="f.path" type="button" :class="['tl-tr', { sel: i === Math.min(fileIdx, files.length - 1) }]" @click="fileIdx = i"><span :class="['badge', badge(f.action)]">{{ f.action }}</span><span class="p">&lrm;{{ f.path }}&lrm;</span></button>
        </div>
        <div class="tl-dd">
          <div v-if="selPt.k === 'copy'" class="tl-ph"><GitFork class="ic" /><h4>{{ t('从 {path}@r{rev} 复制', { path: selPt.from?.path ?? '', rev: selPt.from?.rev ?? "" }) }}</h4><p>{{ t('这次提交把它复制到了新的位置，内容和来源那一版一样。之后两边各改各的。') }}</p><Btn v-if="selPt.from && !lanes.some((x) => x.spec.key.startsWith('url:') && x.spec.key.endsWith(selPt!.from!.path))" size="sm" variant="out" @click="addSource"><Plus class="ic sm" />{{ t('把来源也放进时间线') }}</Btn></div>
          <div v-else-if="selPt.k === 'del'" class="tl-ph"><FileX class="ic" /><h4>{{ t('这次提交删除了它') }}</h4><p>{{ t('要拿回来，在 r{n} 的修订详情里对它用「恢复」。', { n: selPt.rev - 1 }) }}</p></div>
          <div v-else-if="selPt.k === 'move' && !curFile" class="tl-ph"><PencilLine class="ic" /><h4>{{ t('改名 / 搬家') }}</h4><p v-if="selPt.old">{{ t('来源') }} <span class="mono">{{ selPt.old }}</span></p></div>
          <DiffPanel
            v-else-if="curFile && diffWc"
            :key="`w:${curFile.path}`"
            :path="path"
            :file="curFile.path"
            mode="inline"
            :stamp="0"
          />
          <DiffPanel
            v-else-if="curFile && selLane?.data"
            :key="`${selPt.rev}:${curFile.path}`"
            :path="path"
            :file="curFile.path"
            :revision="selPt.rev"
            :base-url="selLane.data.root"
            mode="inline"
            compact
          />
          <div v-else class="tl-ph"><FileDiff class="ic" /><h4>{{ t('没有可显示的文件') }}</h4><Btn v-if="selPt.rev" size="sm" variant="out" @click="toList"><List class="ic sm" />{{ t('在列表里打开 r{rev}', { rev: selPt.rev }) }}</Btn></div>
        </div>
      </div>
    </div>
    <div v-else class="tl-empty"><div><h4>{{ t('点一个点看这次提交') }}</h4><p>{{ t('按住 {mod} 再点另一个点，可以比较两个版本。', { mod }) }}</p></div></div>
  </section>
</template>
