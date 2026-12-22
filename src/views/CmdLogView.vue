<script setup lang="ts">
import {
  Ban, CircleAlert, CircleCheck, Binary, Copy, FileDown, FolderGit2, Info, ListFilter, LockKeyhole, NotebookPen, RefreshCw, ScrollText, Search, Settings, X, Ellipsis,
} from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { saveTextFile } from "../api/bridge";
import { cmdlogExport, cmdlogGet, cmdlogList, cmdlogNote, cmdlogStats, svnCancel } from "../api/svn";
import type { CmdLogEntry, CmdLogFilter, CmdLogItem, CmdLogStats } from "../api/types";
import FilterMenu, { type FilterItem } from "../components/history/FilterMenu.vue";
import Btn from "../components/ui/Btn.vue";
import Dialog from "../components/ui/Dialog.vue";
import Seg from "../components/ui/Seg.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { openContextMenuAt } from "../composables/useContextMenu";
import { useCmdlogStore } from "../stores/cmdlog";
import { usePodStore } from "../stores/pod";
import { useSettingsStore } from "../stores/settings";
import { useTransferStore } from "../stores/transfer";
import { useWorkspaceStore } from "../stores/workspace";
import { metaKeyName } from "../utils/extras";
import "../styles/history.css";
import "../styles/extras.css";

const router = useRouter();
const st = useCmdlogStore();
const ws = useWorkspaceStore();
const settings = useSettingsStore();
const pod = usePodStore();

const PAGE = 100;
const items = ref<CmdLogItem[]>([]);
const total = ref(0);
const stats = ref<CmdLogStats | null>(null);
const loading = ref(true);
const err = ref("");
const detail = ref<CmdLogEntry | null>(null);
const tfs = useTransferStore();
/** Transfer lists live in memory only: after a restart there is nothing to open. */
const xfSession = computed(() => (detail.value ? tfs.forLog(detail.value.subcommand, detail.value.wc, detail.value.started_ms) : null));
const detailBusy = ref(false);
const tab = ref<"out" | "err" | "">("");
const swap = ref(0);
let seq = 0;

const filter = computed<CmdLogFilter>(() => ({ wc: st.wc || undefined, query: st.query.trim() || undefined, result: st.result }));
const filtered = computed(() => !!(st.wc || st.query.trim() || st.result !== "all"));

let followFilter = false;
async function load(more = false) {
  const my = ++seq;
  if (!more) loading.value = true;
  err.value = "";
  try {
    const page = await cmdlogList(filter.value, more ? items.value.length : 0, PAGE);
    if (my !== seq) return;
    items.value = more ? items.value.concat(page.items) : page.items;
    total.value = page.total;
    if (!more) {
      if (st.selected == null || !items.value.some((i) => i.id === st.selected)) {
        if (followFilter || st.selected == null || !(await exists(st.selected))) st.selected = items.value[0]?.id ?? null;
      }
      followFilter = false;
    }
  } catch (e) {
    if (my !== seq) return;
    err.value = e instanceof Error ? e.message : String((e as { message?: string }).message ?? e);
  } finally {
    if (my === seq) loading.value = false;
  }
}
async function exists(id: number) {
  try {
    await cmdlogGet(id);
    return true;
  } catch {
    return false;
  }
}
async function loadStats() {
  try {
    stats.value = await cmdlogStats();
  } catch {
    stats.value = null;
  }
}
async function loadDetail() {
  const id = st.selected;
  if (id == null) {
    detail.value = null;
    return;
  }
  detailBusy.value = true;
  try {
    const d = await cmdlogGet(id);
    if (id !== st.selected) return;
    detail.value = d;
    editing.value = false;
    tab.value = "";
    swap.value++;
  } catch {
    if (id === st.selected) detail.value = null;
  } finally {
    detailBusy.value = false;
  }
}

let qTimer = 0;
watch(() => [st.wc, st.result], () => { followFilter = true; void load(); });
watch(() => st.query, () => {
  window.clearTimeout(qTimer);
  qTimer = window.setTimeout(() => { followFilter = true; void load(); }, 180);
});
watch(() => st.selected, () => void loadDetail());
let poll = 0;
onMounted(async () => {
  await load();
  void loadStats();
  void loadDetail();
  // A running call finishes while the screen is open: look again now and then.
  poll = window.setInterval(() => {
    if (items.value.some((i) => i.result === "running") || detail.value?.result === "running") {
      void load().then(loadDetail);
    }
  }, 1500);
});
onBeforeUnmount(() => {
  window.clearInterval(poll);
  window.clearTimeout(qTimer);
  seq++;
});

// ---- list ----
const day = (ms: number) => {
  const d = new Date(ms);
  const t = new Date();
  const k = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((k(t) - k(d)) / 86_400_000);
  if (diff === 0) return "今天";
  if (diff === 1) return "昨天";
  return `${d.getFullYear() === t.getFullYear() ? "" : `${d.getFullYear()}年`}${d.getMonth() + 1}月${d.getDate()}日`;
};
const startedToday = computed(() => !!detail.value && new Date(detail.value.started_ms).toDateString() === new Date().toDateString());
const p2 = (n: number) => String(n).padStart(2, "0");
const clock = (ms: number) => {
  const d = new Date(ms);
  return `${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}`;
};
const groups = computed(() => {
  const out: { day: string; rows: CmdLogItem[] }[] = [];
  for (const it of items.value) {
    const d = day(it.started_ms);
    const g = out[out.length - 1];
    if (g && g.day === d) g.rows.push(it);
    else out.push({ day: d, rows: [it] });
  }
  return out;
});
const durText = (ms: number | null, running = false) => {
  if (ms == null) return "—";
  const s = ms / 1000;
  return ms < 1000 ? `${Math.round(ms)} 毫秒` : running ? `${s.toFixed(1)} 秒` : `${s.toFixed(1)} 秒`;
};
const isSlow = (it: CmdLogItem) => (it.duration_ms ?? 0) >= 10_000;
const ICONS = { ok: CircleCheck, failed: CircleAlert, cancelled: Ban, running: RefreshCw } as const;
const RESULT_TEXT = { ok: "成功", failed: "失败", cancelled: "已取消", running: "正在运行" } as const;
const wcName = (path: string | null) => (path ? (ws.list.find((w) => w.path === path)?.name ?? path.slice(path.lastIndexOf("/") + 1)) : "");
const wcHue = (path: string | null) => String(settings.hueOf(path).h);

/** The command line as chips: `svn`, the subcommand in bold, arguments, fixed arguments dimmed, masked parts as a lock chip. */
const FIXED = new Set(["--non-interactive", "--trust-server-cert-failures", "--config-option"]);
interface Tok { t: "svn" | "sub" | "arg" | "fixed" | "mask"; s: string; pre?: string; post?: string }
function tokens(c: CmdLogItem | CmdLogEntry): Tok[] {
  const raw = "args" in c ? c.args : c.command.split(" ").slice(1);
  const out: Tok[] = [{ t: "svn", s: "svn" }];
  let sub = false;
  let skipNext = false;
  for (const a of raw) {
    if (skipNext) {
      out.push({ t: "fixed", s: a });
      skipNext = false;
      continue;
    }
    if (!sub && !a.startsWith("-")) {
      out.push({ t: "sub", s: a });
      sub = true;
      continue;
    }
    if (FIXED.has(a) || a.startsWith("--non-interactive")) {
      out.push({ t: "fixed", s: a });
      if (a === "--config-option") skipNext = true;
      continue;
    }
    if (a.includes("••••••")) {
      const i = a.indexOf("••••••");
      const pre = a.slice(0, i);
      const post = a.slice(i + 6);
      out.push({ t: "mask", s: a, pre, post });
      continue;
    }
    out.push({ t: "arg", s: a });
  }
  return out;
}
const lineTokens = (c: CmdLogItem) => tokens(c).filter((t) => t.t !== "fixed");
const full = computed(() => (detail.value ? tokens(detail.value) : []));

function mark(s: string): { text: string; hit: boolean }[] {
  const q = st.query.trim();
  if (!q) return [{ text: s, hit: false }];
  const out: { text: string; hit: boolean }[] = [];
  const low = s.toLowerCase();
  const ql = q.toLowerCase();
  let i = 0;
  for (;;) {
    const j = low.indexOf(ql, i);
    if (j < 0) break;
    if (j > i) out.push({ text: s.slice(i, j), hit: false });
    out.push({ text: s.slice(j, j + q.length), hit: true });
    i = j + q.length;
  }
  if (i < s.length) out.push({ text: s.slice(i), hit: false });
  return out.length ? out : [{ text: s, hit: false }];
}

// ---- filters ----
const wcItems = computed<FilterItem[]>(() => [{ value: "", label: "全部工作副本" }, ...ws.list.map((w) => ({ value: w.path, label: w.name, sub: w.path }))]);
const wcLabel = computed(() => (st.wc ? wcName(st.wc) : "全部工作副本"));
const RES_ITEMS: FilterItem[] = [
  { value: "all", label: "全部结果" },
  { value: "failed", label: "失败和取消" },
  { value: "slow", label: "超过 10 秒" },
];
const resLabel = computed(() => ({ all: "全部结果", failed: "失败和取消", slow: "超过 10 秒" })[st.result]);
function resetFilters() {
  st.reset();
}

// ---- detail ----
const cwdText = computed(() => detail.value?.cwd ?? "—");
const outLines = computed(() => (detail.value?.stdout ? detail.value.stdout.replace(/\n$/, "").split("\n") : []));
const errLines = computed(() => (detail.value?.stderr ? detail.value.stderr.replace(/\n$/, "").split("\n") : []));
const curTab = computed<"out" | "err">(() => tab.value || (detail.value?.result === "failed" && errLines.value.length ? "err" : "out"));
const lines = computed(() => (curTab.value === "err" ? errLines.value : outLines.value));
async function copyText(text: string, what: string) {
  try {
    await navigator.clipboard.writeText(text);
    pod.result({ wcPath: null, tone: "ok", title: `已复制${what}`, ttl: 2200 });
  } catch {
    pod.result({ wcPath: null, tone: "err", title: "没能复制", persistent: true });
  }
}
const cmdPlain = () => detail.value ? `svn ${detail.value.args.join(" ")}` : "";
async function stop() {
  const d = detail.value;
  if (!d) return;
  try {
    await svnCancel(d.subcommand);
  } catch {
    /* it may have finished */
  }
  window.setTimeout(() => void load().then(loadDetail), 400);
}
function moreMenu(e: MouseEvent) {
  const d = detail.value;
  if (!d) return;
  openContextMenuAt(e.currentTarget as HTMLElement, [
    { label: "复制完整命令", icon: Copy, run: () => void copyText(cmdPlain(), "命令") },
    { label: "只看这个工作副本", icon: FolderGit2, disabled: !d.wc, run: () => (st.wc = d.wc ?? "") },
    { label: "加一条备注", icon: NotebookPen, run: () => startNote() },
  ]);
}

// ---- note ----
const editing = ref(false);
const draft = ref("");
const noteEl = ref<HTMLTextAreaElement | null>(null);
function startNote() {
  draft.value = detail.value?.note ?? "";
  editing.value = true;
  void nextTick(() => {
    noteEl.value?.focus();
    noteEl.value?.setSelectionRange(draft.value.length, draft.value.length);
  });
}
async function saveNote() {
  const d = detail.value;
  if (!d) return;
  try {
    await cmdlogNote(d.id, draft.value.trim());
    d.note = draft.value.trim();
    d.has_note = !!d.note;
    const it = items.value.find((i) => i.id === d.id);
    if (it) it.has_note = d.has_note;
    editing.value = false;
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: "没能保存备注", sub: String((e as { message?: string }).message ?? e), persistent: true });
  }
}
function onNoteKey(e: KeyboardEvent) {
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    void saveNote();
  } else if (e.key === "Escape") {
    e.stopPropagation();
    editing.value = false;
  }
}

// ---- export / clear ----
const exportOpen = ref(false);
const exportScope = ref<"filtered" | "all">("filtered");
const exportFmt = ref<"text" | "json">("text");
const exportBusy = ref(false);
async function doExport() {
  exportBusy.value = true;
  try {
    const f: CmdLogFilter = exportScope.value === "filtered" ? { ...filter.value } : {};
    const text = await cmdlogExport(f, exportFmt.value);
    const stamp = new Date();
    const name = `opensvn-命令记录-${stamp.getFullYear()}${p2(stamp.getMonth() + 1)}${p2(stamp.getDate())}.${exportFmt.value === "json" ? "json" : "log"}`;
    const where = await saveTextFile({ text, defaultName: name, title: "导出命令记录" });
    exportOpen.value = false;
    if (where) pod.result({ wcPath: null, tone: "ok", title: "命令记录已导出", sub: where, ttl: 4000 });
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: "没能导出", sub: String((e as { message?: string }).message ?? e), persistent: true });
  } finally {
    exportBusy.value = false;
  }
}
const sizeText = (b: number) => (b >= 1024 * 1024 ? `${(b / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`);

// ---- keyboard ----
function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const i = items.value.findIndex((x) => x.id === st.selected);
  const n = items.value[Math.max(0, Math.min(items.value.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
  if (n) {
    e.preventDefault();
    st.selected = n.id;
    void nextTick(() => document.querySelector(".cl-r.sel")?.scrollIntoView({ block: "nearest" }));
  }
}
onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
function toSettings() {
  void router.push({ path: "/settings", query: { section: "log" } });
}
const mod = metaKeyName();
const empty = computed(() => !loading.value && !err.value && items.value.length === 0);
</script>

<template>
  <div class="h2-bar">
    <h1>命令记录</h1>
    <span class="h2-sub">OpenSvn 运行过的 svn 命令</span>
    <span class="h2-sp" />
    <label :class="['h2-field', { filled: st.query }]">
      <Search class="ic" aria-hidden="true" />
      <input v-model="st.query" type="text" placeholder="搜命令、输出或备注" aria-label="搜索命令记录" />
      <button v-if="st.query" type="button" class="h2-clr" aria-label="清除" title="清除" @click="st.query = ''"><X class="ic" /></button>
    </label>
    <FilterMenu :icon="FolderGit2" :label="wcLabel" :active="!!st.wc" :items="wcItems" :selected="st.wc" :width="240" title="只看一个工作副本" @pick="st.wc = String($event)" />
    <FilterMenu :icon="ListFilter" :label="resLabel" :active="st.result !== 'all'" :items="RES_ITEMS" :selected="st.result" :width="180" @pick="st.result = $event as 'all' | 'failed' | 'slow'" />
    <Btn variant="glass" :disabled="!total && !filtered" @click="exportOpen = true"><FileDown class="ic" />导出…</Btn>
  </div>

  <div class="h2-canvas canvas-cl">
    <section class="paper cl-list" aria-label="命令列表">
      <div v-if="loading" class="cl-sk"><div v-for="n in 7" :key="n" class="cl-r"><Skeleton shape="sq" :w="18" :h="18" /><div class="m"><Skeleton :w="`${60 - n * 3}%`" :h="12" /><Skeleton :w="120" :h="10" style="margin-top: 7px" /></div></div></div>
      <div v-else-if="err" class="cl-empty"><div><div class="ic-box"><CircleAlert class="ic" /></div><h3>没能读取命令记录</h3><p>{{ err }}</p><Btn size="sm" variant="out" @click="load()"><RefreshCw class="ic sm" />重试</Btn></div></div>
      <div v-else-if="empty && !filtered" class="cl-empty">
        <div>
          <div class="ic-box"><ScrollText class="ic" /></div>
          <h3>还没有命令记录</h3>
          <p>OpenSvn 每运行一条 svn 命令，都会记在这里：命令、用了多久、结果和输出。只存在这台电脑上，保留最近 {{ settings.cmdlogDays }} 天。</p>
          <Btn size="sm" variant="out" style="margin-top: 12px" @click="toSettings"><Settings class="ic sm" />命令记录设置</Btn>
        </div>
      </div>
      <div v-else-if="empty" class="cl-empty">
        <div>
          <div class="ic-box"><Search class="ic" /></div>
          <h3>没有匹配的记录</h3>
          <p>搜索会找命令、输出和备注。换个关键词，或者把筛选放宽。</p>
          <Btn size="sm" variant="out" @click="resetFilters">清除筛选</Btn>
        </div>
      </div>
      <template v-else>
        <div class="scroll" tabindex="0">
          <template v-for="g in groups" :key="g.day">
            <div class="cl-day">{{ g.day }}<span class="ct">{{ g.rows.length }}</span></div>
            <div v-for="c in g.rows" :key="c.id" :class="['cl-r', `st-${c.result}`, { sel: st.selected === c.id }]" role="button" tabindex="-1" @click="st.selected = c.id">
              <span class="st"><component :is="ICONS[c.result]" :class="['ic', { spin: c.result === 'running' }]" /></span>
              <div class="m">
                <div class="clc mono">
                  <template v-for="(k, i) in lineTokens(c)" :key="i">
                    <span v-if="k.t === 'svn'" class="sv">svn </span>
                    <b v-else-if="k.t === 'sub'">{{ k.s }} </b>
                    <span v-else-if="k.t === 'mask'" class="ar">{{ k.pre }}<span class="mk" title="密码已打码，记录里不存原文"><LockKeyhole class="ic" />••••••</span>{{ k.post }} </span>
                    <span v-else class="ar"><template v-for="(m, j) in mark(k.s)" :key="j"><mark v-if="m.hit">{{ m.text }}</mark><template v-else>{{ m.text }}</template></template> </span>
                  </template>
                </div>
                <div class="sub">
                  <span class="wcd" :style="{ '--wh': wcHue(c.wc) }"></span>
                  <span class="nm">{{ c.wc ? wcName(c.wc) : "不在工作副本里" }}</span>
                  <span v-if="c.has_note" class="nt" title="有备注"><NotebookPen class="ic" /></span>
                </div>
              </div>
              <div class="rt"><span class="mono t">{{ clock(c.started_ms) }}</span><span :class="['mono', 'du', { slow: isSlow(c) }]">{{ c.result === "running" ? durText(Date.now() - c.started_ms, true) : durText(c.duration_ms) }}</span></div>
            </div>
          </template>
          <div v-if="items.length < total" class="cl-more"><Btn size="sm" variant="out" @click="load(true)">再读 {{ Math.min(PAGE, total - items.length) }} 条</Btn></div>
        </div>
        <div class="cl-foot">
          <span>{{ filtered ? `筛出 ${total} 条，` : "" }}保留最近 {{ settings.cmdlogDays }} 天，共 {{ stats?.count ?? total }} 条</span>
          <span class="sp" />
          <Btn variant="link" size="xs" @click="toSettings"><Settings class="ic sm" />设置</Btn>
        </div>
      </template>
    </section>

    <section class="paper cl-insp" aria-label="命令详情">
      <div v-if="!detail" class="cl-empty"><div><div class="ic-box"><ScrollText class="ic" /></div><h3>{{ detailBusy ? "正在读取…" : "选一条记录" }}</h3></div></div>
      <div v-else :key="detail.id" :class="['swap-w']">
        <div class="cl-h">
          <span :class="['cl-sti', `st-${detail.result}`]"><component :is="ICONS[detail.result]" :class="['ic', { spin: detail.result === 'running' }]" /></span>
          <div class="t">
            <div class="fn mono">svn {{ detail.subcommand }}</div>
            <div class="fk">{{ RESULT_TEXT[detail.result] }}　{{ detail.result === "running" ? `已运行 ${durText(Date.now() - detail.started_ms)}` : `用了 ${durText(detail.duration_ms)}` }}{{ isSlow(detail) ? "（比较慢）" : "" }}</div>
          </div>
          <Btn v-if="detail.result === 'running'" size="sm" variant="out" @click="stop"><X class="ic sm" />停止</Btn>
          <Btn v-if="xfSession" size="sm" variant="out" @click="tfs.openPanel(xfSession.id); router.push('/workspace')">传输清单</Btn>
          <Btn size="sm" variant="out" @click="copyText(cmdPlain(), '命令')"><Copy class="ic sm" />复制命令</Btn>
          <Btn size="sm" variant="ghost" icon title="更多" aria-label="更多" @click="moreMenu"><Ellipsis class="ic" /></Btn>
        </div>
        <div class="cl-cmd mono">
          <template v-for="(k, i) in full" :key="i">
            <span v-if="k.t === 'svn'" class="sv">svn </span>
            <b v-else-if="k.t === 'sub'">{{ k.s }} </b>
            <span v-else-if="k.t === 'fixed'" class="fx" title="OpenSvn 每次都会加的参数">{{ k.s }} </span>
            <span v-else-if="k.t === 'mask'" class="ar">{{ k.pre }}<span class="mk" :title="k.pre ? '地址里的密码已打码，记录里不存原文' : '密码已打码，记录里不存原文'"><LockKeyhole class="ic" />••••••</span>{{ k.post }} </span>
            <span v-else class="ar"><template v-for="(m, j) in mark(k.s)" :key="j"><mark v-if="m.hit">{{ m.text }}</mark><template v-else>{{ m.text }}</template></template> </span>
          </template>
        </div>
        <div class="cl-facts">
          <span>工作副本</span><span><template v-if="detail.wc"><span class="wcd" :style="{ '--wh': wcHue(detail.wc) }"></span>{{ wcName(detail.wc) }}</template><template v-else>不在工作副本里</template></span>
          <span>目录</span><span><span class="mono" :title="cwdText">{{ cwdText }}</span></span>
          <span>开始</span><span class="mono">{{ startedToday ? "" : day(detail.started_ms) + " " }}{{ clock(detail.started_ms) }}</span>
        </div>
        <div class="cl-tabs">
          <Seg :model-value="curTab" :options="[{ value: 'out', label: `输出${outLines.length ? ' ' + outLines.length : ''}` }, { value: 'err', label: `错误${errLines.length ? ' ' + errLines.length : ''}` }]" @update:model-value="tab = $event as 'out' | 'err'" />
          <span class="sp"></span>
          <Btn size="xs" variant="ghost" icon title="复制输出" aria-label="复制输出" :disabled="!lines.length" @click="copyText(lines.join('\n'), '输出')"><Copy class="ic" /></Btn>
        </div>
        <div class="cl-ob">
          <div v-if="detail.binary_size && curTab === 'out'" class="cl-bin"><Binary class="ic" /><span>二进制输出，{{ sizeText(detail.binary_size) }}，没有存</span></div>
          <div v-else-if="!lines.length" class="cl-bin"><Info class="ic" /><span>{{ curTab === "err" ? "没有错误输出" : detail.result === "running" ? "等待输出…" : "没有输出" }}</span></div>
          <div v-else :class="['cl-out', 'mono', curTab]">
            <div v-for="(l, k) in lines" :key="k" class="ol"><span class="g">{{ k + 1 }}</span><span class="c"><template v-for="(m, j) in mark(l)" :key="j"><mark v-if="m.hit">{{ m.text }}</mark><template v-else>{{ m.text }}</template></template>{{ l ? "" : " " }}</span></div>
            <div v-if="detail.result === 'running'" class="ol"><span class="g"></span><span class="c"><span class="cl-caret"></span></span></div>
            <div v-if="detail.truncated" class="ol more"><span class="g"></span><span class="c">输出太长，只存了前 64 KB。导出后看已存的部分</span></div>
          </div>
        </div>
        <div v-if="editing" class="cl-note edit">
          <textarea ref="noteEl" v-model="draft" rows="2" placeholder="写点什么：为什么失败、后来怎么解决的。写了备注的记录不会被自动清理。" @keydown="onNoteKey"></textarea>
          <div class="b"><span class="muted">{{ mod }} Enter 保存</span><Btn size="xs" variant="out" @click="editing = false">取消</Btn><Btn size="xs" variant="primary" @click="saveNote">保存</Btn></div>
        </div>
        <div v-else-if="detail.note" class="cl-note has" title="点一下修改" @click="startNote"><NotebookPen class="ic" /><span>{{ detail.note }}</span></div>
        <button v-else class="cl-note add" @click="startNote"><NotebookPen class="ic" />加一条备注</button>
      </div>
    </section>
  </div>

  <Dialog :open="exportOpen" title="导出命令记录" :icon="FileDown" :width="440" @close="exportOpen = false">
    <p class="dlg-desc">写成一个文件，方便发给同事或附在问题单里。</p>
    <div class="ex-opts">
      <div class="ex-l">范围</div>
      <label :class="['rd', { on: exportScope === 'filtered' }]" @click.prevent="exportScope = 'filtered'"><span class="rdo"></span><span><b>现在筛出来的 {{ total }} 条</b><small>{{ st.wc ? wcName(st.wc) + "，" : "" }}{{ st.query ? `搜「${st.query}」，` : "" }}{{ resLabel }}</small></span></label>
      <label :class="['rd', { on: exportScope === 'all' }]" @click.prevent="exportScope = 'all'"><span class="rdo"></span><span><b>全部 {{ stats?.count ?? "" }} 条</b><small>最近 {{ settings.cmdlogDays }} 天</small></span></label>
      <div class="ex-l">格式</div>
      <Seg v-model="exportFmt" :options="[{ value: 'text', label: '文本（.log）' }, { value: 'json', label: 'JSON' }]" />
    </div>
    <div class="note info"><LockKeyhole class="ic" /><span>密码和地址里的密码在写进记录之前就打了码，导出的文件里也是 <span class="mono">••••••</span>。</span></div>
    <template #footer>
      <Btn variant="out" @click="exportOpen = false">取消</Btn>
      <Btn variant="primary" :loading="exportBusy" @click="doExport"><FileDown class="ic" />导出…</Btn>
    </template>
  </Dialog>
</template>
