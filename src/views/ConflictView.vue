<script setup lang="ts">
import { t } from "../i18n";
import { ArchiveRestore, Check, ChevronDown, ChevronUp, Folder, GitMerge, Upload } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import ConflictPanel from "../components/conflict/ConflictPanel.vue";
import ConflictSkeleton from "../components/conflict/ConflictSkeleton.vue";
import Btn from "../components/ui/Btn.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import WcFormatCard from "../components/access/WcFormatCard.vue";
import { useAccessStore } from "../stores/access";
import Skeleton from "../components/ui/Skeleton.vue";
import { useCommitStore } from "../stores/commit";
import { useConflictStore } from "../stores/conflict";
import { usePodStore, type PodButton, type PodTone } from "../stores/pod";
import { useTmStore } from "../stores/timemachine";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import { categoryOf, isCommitable, splitPath } from "../utils/wc";

/** 冲突视图（handoff 4.7）：左边有冲突的文件，右边逐个解决。状态舱显示冲突进度。 */
const ws = useWorkspaceStore();
const wc = useWcStore();
const view = useWsViewStore();
const cf = useConflictStore();
const cs = useCommitStore();
const pod = usePodStore();
const tm = useTmStore();
const route = useRoute();
const router = useRouter();

const access = useAccessStore();
const path = computed(() => ws.currentPath ?? "");
const fmtIssue = computed(() => access.issueOf(path.value));
const snap = computed(() => wc.snap(path.value));
const firstLoad = computed(() => !!path.value && !snap.value && !wc.errors[path.value]);
const loadError = computed(() => (path.value ? wc.errors[path.value] : null));
const keyOf = (p: string) => `${path.value}\u0000${p}`;

// ---- 文件列表：现有冲突 + 这次已经解决的（划线留在列表里） ----
const live = computed(() =>
  (snap.value?.items ?? [])
    .filter((s) => categoryOf(s) === "conflict")
    .map((s) => s.path),
);
const liveSet = computed(() => new Set(live.value));
const taggedPaths = computed(() =>
  Object.keys(cf.resolvedTags)
    .filter((k) => k.startsWith(`${path.value}\u0000`))
    .map((k) => k.slice(path.value.length + 1)),
);
const order = ref<string[]>([]);
watch(
  [live, taggedPaths, path],
  ([l, t], [, , prevPath]) => {
    if (prevPath !== undefined && prevPath !== path.value) order.value = [];
    for (const p of [...l, ...t]) if (!order.value.includes(p)) order.value.push(p);
  },
  { immediate: true },
);
watch(
  live,
  (l) => {
    if (!path.value || !snap.value) return;
    cf.observe(path.value, l);
    cf.prefetch(path.value, l);
  },
  { immediate: true },
);
const isSolved = (p: string) => !!cf.settling[keyOf(p)] || (!liveSet.value.has(p) && !!cf.resolvedTags[keyOf(p)]);
const rows = computed(() => order.value.filter((p) => liveSet.value.has(p) || !!cf.resolvedTags[keyOf(p)]));
const unresolved = computed(() => rows.value.filter((p) => !isSolved(p)));

interface Row {
  p: string;
  name: string;
  dir: string;
  isDir: boolean;
  solved: boolean;
  tag: { text: string; cls: string };
}
function stateTag(p: string, solved: boolean): { text: string; cls: string } {
  if (solved) return { text: t("已解决"), cls: "ok" };
  const st = cf.get(path.value, p);
  if (st?.save === "saving") return { text: t("保存中"), cls: "pri" };
  if (st?.save === "failed") return { text: t("保存失败"), cls: "conf" };
  const s = snap.value?.items.find((x) => x.path === p);
  const kind = st?.detail?.kind ?? (s?.conflict_kinds?.[0] ?? s?.conflict_kind ?? "text");
  if (kind === "tree") return { text: t("树冲突"), cls: "conf" };
  if (kind === "property") return { text: t("属性"), cls: "conf" };
  if (kind === "binary") return { text: t("二进制"), cls: "conf" };
  const n = st?.detail?.blocks.length ?? 0;
  if (!n) return { text: t("文本"), cls: "conf" };
  const done = cf.chosenCount(st);
  if (done >= n && !st?.editing) return { text: t("待保存 {done} / {n}", { done: n, n }), cls: "ok" };
  if (done > 0) return { text: t("文本 {done} / {n}", { done, n }), cls: "mod" };
  return { text: t("文本 {n} 处", { n }), cls: "conf" };
}
const rowViews = computed<Row[]>(() =>
  rows.value.map((p) => {
    const st = cf.get(path.value, p);
    const isDir = !!st?.detail?.is_dir && st.detail.kind === "property";
    const sp = splitPath(p.replace(/\/$/, ""));
    const solved = isSolved(p);
    return { p, name: sp.name || p, dir: sp.dir, isDir, solved, tag: stateTag(p, solved) };
  }),
);
const rowOf = (p: string | null) => rowViews.value.find((r) => r.p === p) ?? null;

// ---- 选中 ----
const sel = ref<string | null>(null);
/** 同一个 query 文件只在第一次生效，之后用户自己点别的文件不被拉回去。 */
const pickedByQuery = new Set<string>();
function firstOpen(after?: string): string | null {
  const list = rows.value;
  const from = after ? list.indexOf(after) : -1;
  for (let k = 1; k <= list.length; k++) {
    const p = list[(from + k) % list.length];
    if (p !== after && !isSolved(p)) return p;
  }
  return null;
}
watch(
  [() => route.query.file, rows],
  () => {
    const q = typeof route.query.file === "string" ? route.query.file : null;
    if (q && rows.value.includes(q) && sel.value !== q && !pickedByQuery.has(q)) {
      pickedByQuery.add(q);
      sel.value = q;
      return;
    }
    if (!sel.value || !rows.value.includes(sel.value)) sel.value = firstOpen() ?? rows.value[0] ?? null;
  },
  { immediate: true },
);
watch(
  () => route.query.file,
  () => pickedByQuery.clear(),
);
watch(sel, (p) => {
  if (!p) return;
  view.focus = p;
  view.selected = [p];
  view.anchor = p;
});

const focus = computed(() => rowOf(sel.value));
const focusSolved = computed(() => !!focus.value?.solved);

// ---- 解决后 0.9 秒切到下一个文件（全部解决则进入完成页） ----
const hold = ref(false);
let holdTimer = 0;
watch(
  () => (sel.value ? isSolved(sel.value) : false),
  (solved) => {
    if (!solved) return;
    const was = sel.value;
    hold.value = true;
    window.clearTimeout(holdTimer);
    holdTimer = window.setTimeout(() => {
      hold.value = false;
      if (sel.value !== was) return;
      const next = firstOpen(was ?? undefined);
      if (next) sel.value = next;
    }, 900);
  },
);
onBeforeUnmount(() => window.clearTimeout(holdTimer));

const allDone = computed(() => rows.value.length > 0 && unresolved.value.length === 0 && !hold.value);
const total = computed(() => (cf.done?.path === path.value ? cf.done.total : rows.value.length));
const stat = computed(() => (focus.value && snap.value ? snap.value.stats[focus.value.p] ?? null : null));

onMounted(() => {
  if (path.value && !snap.value) void wc.refresh(path.value);
});

// ---- 列表键盘：↑ ↓ 换文件 ----
function onListKey(e: KeyboardEvent) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const i = rows.value.indexOf(sel.value ?? "");
  const next = rows.value[Math.max(0, Math.min(rows.value.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
  if (!next || next === sel.value) return;
  e.preventDefault();
  sel.value = next;
  void Promise.resolve().then(() => (document.querySelector(".cf-row.sel") as HTMLElement | null)?.focus());
}

// ---- 状态舱：冲突进度（handoff 3.2） ----
const mq = window.matchMedia("(max-width: 1099px)");
const narrow = ref(mq.matches);
const onMq = () => (narrow.value = mq.matches);
mq.addEventListener("change", onMq);
onBeforeUnmount(() => mq.removeEventListener("change", onMq));

const commitCount = computed(() => {
  const items = snap.value?.items ?? [];
  const off = new Set(cs.unchecked[path.value] ?? []);
  return items.filter((s) => isCommitable(categoryOf(s)) && !off.has(s.path)).length;
});
function goCommit(): void {
  void router.push({ name: "commit" });
}
const POD_ID = "cf-progress";
interface PodIn {
  tone: PodTone;
  title: string;
  sub?: string;
  progress?: number | null;
  buttons?: PodButton[];
}
const podInput = computed<PodIn | null>(() => {
  if (firstLoad.value || !rows.value.length) return null;
  if (allDone.value) {
    return {
      tone: "ok" as const,
      title: t("全部 {total} 个冲突已解决，当前工作副本有 {n} 个改动可以提交", { total: total.value, n: commitCount.value }),
      buttons: [{ label: t("前往提交"), kind: "primary" as const, icon: Upload, run: goCommit }],
    };
  }
  const file = sel.value;
  const st = file ? cf.get(path.value, file) : null;
  const left = unresolved.value.length;
  const idle = { tone: "dot" as const, title: t("还有 {n} 个文件有冲突", { n: left }), sub: t("全部解决后才能提交") };
  if (!file || !st || focusSolved.value) return idle;
  if (st.save === "saving") return { tone: "spin" as const, title: t("正在将合并结果写入工作副本并执行标记已解决"), progress: null };
  const isText = st.detail?.kind === "text";
  if (st.save === "failed") {
    return {
      tone: "err" as const,
      title: t("标记已解决失败"),
      sub: isText ? t("下方选择都还在") : t("你的选择还在"),
      buttons: isText && cf.allChosen(st) ? [{ label: t("重试保存并标记已解决"), kind: "primary" as const, run: () => void cf.saveBlocks(path.value, file) }] : [],
    };
  }
  if (!st.detail || !isText) return idle;
  const n = st.detail.blocks.length;
  if (st.editing) return { tone: "warn" as const, title: t("请先点击「完成编辑」或「取消」结束第 {n} 处手动编辑", { n: st.editing.index + 1 }) };
  const done = cf.chosenCount(st);
  if (n > 0 && done === n) {
    return {
      tone: "ok" as const,
      title: t("{n} 处冲突已全部处理", { n }),
      sub: narrow.value ? "" : t("保存后将写回文件、标记已解决并清理 .mine 等辅助文件"),
      buttons: [{ label: t("保存并标记已解决"), kind: "primary" as const, icon: Check, run: () => void cf.saveBlocks(path.value, file) }],
    };
  }
  return {
    tone: "dot" as const,
    title: t("{done} / {n}  本文件还有 {left} 处没选", { done, n, left: n - done }),
    buttons: n > 1
      ? [
          { label: t("上一处"), kind: "secondary" as const, icon: ChevronUp, run: () => cf.goBlock(st, -1) },
          { label: t("下一处"), kind: "secondary" as const, icon: ChevronDown, run: () => cf.goBlock(st, 1) },
        ]
      : [],
  };
});
watch(
  podInput,
  (v) => {
    if (v) pod.conflict({ id: POD_ID, ...v });
    else pod.clear(POD_ID);
  },
  { immediate: true, flush: "post" },
);
onBeforeUnmount(() => {
  pod.clear(POD_ID);
  cf.closeDone();
});
</script>

<template>
  <header class="ws-bar">
    <h1>{{ t("解决冲突") }}</h1>
    <span v-if="unresolved.length && !fmtIssue" class="cf-sub">{{ t("{n} 个文件", { n: unresolved.length }) }}</span>
    <span class="cf-sp" />
    <Btn v-if="!fmtIssue" variant="glass" :icon="narrow" :on="tm.open" data-tm-button :title="narrow ? t('时光机') : undefined" @click="tm.toggle()"><ArchiveRestore class="ic" /><template v-if="!narrow">{{ t("时光机") }}</template></Btn>
  </header>

  <WcFormatCard v-if="fmtIssue" :path="path" :narrow="narrow" />
  <div v-else-if="firstLoad" class="cf-canvas" aria-busy="true">
    <div class="paper cf-list">
      <div class="cf-lh"><span class="cf-sk-t"><Skeleton :w="84" /></span></div>
      <div class="cf-rows">
        <div v-for="i in 5" :key="i" class="cf-row cf-sk-row">
          <Skeleton shape="sq" class="cf-sk-bd" />
          <div class="cf-row-t"><span class="cf-sk-nm"><Skeleton :w="`${50 + (i % 3) * 14}%`" :h="12" /></span><span class="cf-sk-k2"><Skeleton class="soft" :w="`${70 - (i % 2) * 20}%`" :h="9" /></span></div>
          <Skeleton class="cf-sk-tag" :w="44 + (i % 3) * 8" :h="20" />
        </div>
      </div>
    </div>
    <div class="paper cf-body"><ConflictSkeleton /></div>
  </div>
  <div v-else-if="loadError" class="paper cf-fill">
    <ErrorState :title="t('读取工作副本状态失败')" :detail="loadError.message">
      <Btn @click="wc.refresh(path)">{{ t("重试") }}</Btn>
    </ErrorState>
  </div>
  <div v-else-if="!rows.length" class="paper cf-fill">
    <EmptyState :title="t('没有冲突')" :desc="t('更新后如果服务器的改动和本地改动落在同一处，冲突文件会出现在这里。')" tone="ok">
      <template #icon><GitMerge /></template>
    </EmptyState>
  </div>
  <div v-else-if="allDone" class="paper cf-fill">
    <EmptyState :title="t('全部冲突已解决')" :desc="t('{n} 个文件都已标记解决，处理前的版本都存了快照，可以在时光机里恢复。', { n: total })" tone="ok">
      <template #icon><Check /></template>
      <Btn variant="primary" size="big" @click="goCommit"><Upload class="ic" />{{ t("前往提交") }}</Btn>
    </EmptyState>
  </div>
  <div v-else class="cf-canvas">
    <aside class="paper cf-list" :aria-label="t('有冲突的文件')">
      <div class="cf-lh">{{ t("有冲突的文件") }}<span class="ct">{{ unresolved.length }}</span></div>
      <div class="cf-rows" role="listbox" @keydown="onListKey">
        <button
          v-for="r in rowViews"
          :key="r.p"
          type="button"
          role="option"
          :aria-selected="sel === r.p"
          :class="['cf-row', { sel: sel === r.p, solved: r.solved }]"
          :title="r.p"
          @click="sel = r.p"
        >
          <span :class="['badge', r.solved ? 'A' : 'C']" :aria-label="r.solved ? t('已解决') : t('冲突')"><Check v-if="r.solved" class="ic" /><template v-else>C</template></span>
          <span class="cf-row-t">
            <span class="nm"><Folder v-if="r.isDir" class="ic" /><span class="trunc">{{ r.name }}</span></span>
            <span class="k2 trunc">{{ r.dir ? `\u200E${r.dir}\u200E` : t('工作副本根目录') }}</span>
          </span>
          <span :class="['tag', r.tag.cls]">{{ r.tag.text }}</span>
        </button>
      </div>
    </aside>
    <section class="paper cf-body">
      <EmptyState v-if="focus && focusSolved" :title="t('{name} 已解决', { name: focus.name })" :desc="t('处理前的版本已存快照，可以在时光机里恢复。')" tone="ok">
        <template #icon><Check /></template>
      </EmptyState>
      <ConflictPanel v-else-if="focus" :path="path" :file="focus.p" :name="focus.name" :dir="focus.dir" :stat="stat" :stamp="view.stamp" />
    </section>
  </div>
</template>

<style>
.cf-sub { font-size: 13px; color: var(--ink-3); white-space: nowrap; flex: none; }
.cf-sp { flex: 1; }
</style>
