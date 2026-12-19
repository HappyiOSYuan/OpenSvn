<script setup lang="ts">
import { Archive, ArchiveRestore, RefreshCw, Search, Settings, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import type { SnapshotSummary } from "../../api/types";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import SnapRow from "./SnapRow.vue";
import { dayLabel, sizeText } from "./tmUtil";

/** 抽屉：快照列表（tm handoff 2.2、2.3、2.12、2.13；redesign-full 3.10）。 */
const tm = useTmStore();
const router = useRouter();

type FlatRow = { key: string; day: string; s: null } | { key: string; day: ""; s: SnapshotSummary };
/** 按天分组摊平成一列：分组标题和快照行各占一项，TransitionGroup 才能给每一项做收起动画。 */
const flat = computed<FlatRow[]>(() => {
  const out: FlatRow[] = [];
  let last = "";
  for (const s of tm.shown) {
    const day = dayLabel(s.created_at);
    if (day !== last) {
      out.push({ key: `day:${day}`, day, s: null });
      last = day;
    }
    out.push({ key: s.id, day: "", s });
  }
  return out;
});
const quotaText = computed(() => (tm.quotaMb >= 1024 ? `${tm.quotaMb / 1024} GB` : `${tm.quotaMb} MB`));

const scroller = ref<HTMLElement | null>(null);
/** 快照之间用 ↑ ↓ 移动焦点，Enter / → 展开，← 收起。 */
function onListKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement;
  if (!t.classList.contains("snap-r")) return;
  const els = Array.from(scroller.value?.querySelectorAll<HTMLElement>(".snap-r") ?? []);
  const i = els.indexOf(t);
  const id = t.dataset.id ?? "";
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    els[Math.max(0, Math.min(els.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
  } else if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") {
    e.preventDefault();
    if (e.key !== "ArrowRight" || tm.expanded !== id) void tm.expand(id);
  } else if (e.key === "ArrowLeft" && tm.expanded === id) {
    e.preventDefault();
    tm.collapse();
  }
}

function toSettings() {
  tm.close();
  void router.push({ name: "settings", query: { section: "snapshots" } });
}
</script>

<template>
  <div class="tm-step">
    <div class="tm-h">
      <ArchiveRestore class="ic tm-hi" aria-hidden="true" />
      <h3>时光机</h3>
      <span v-if="tm.list.length" class="tm-ct">{{ tm.list.length }} 条</span>
      <span class="tm-sp" />
      <Btn variant="ghost" size="sm" icon title="关闭" @click="tm.close()"><X /></Btn>
    </div>

    <div v-if="tm.list.length" class="tm-search">
      <label :class="['field-in', { filled: tm.query }]">
        <Search class="ic sm" aria-hidden="true" />
        <input v-model="tm.query" data-autofocus type="text" placeholder="按文件名筛选快照" aria-label="按文件名筛选快照" />
        <button v-if="tm.query" type="button" class="ws-clr" aria-label="清除筛选" @click="tm.query = ''"><X class="ic xs" /></button>
      </label>
    </div>

    <div ref="scroller" class="tm-scroll" @keydown="onListKey">
      <template v-if="tm.phase === 'loading' && !tm.list.length">
        <div v-for="i in 3" :key="i" class="snap"><div class="snap-r"><Skeleton shape="sq" /><div class="tm-sk"><Skeleton :w="`${60 + i * 8}%`" /><Skeleton class="soft" :w="`${80 - i * 10}%`" /><Skeleton class="soft" :w="90" /></div></div></div>
      </template>
      <div v-else-if="tm.phase === 'error'" class="tm-empty q">
        <p>{{ tm.loadError || "没能读取快照" }}</p>
        <Btn variant="out" size="sm" @click="tm.reload()"><RefreshCw class="ic sm" />重试</Btn>
      </div>
      <div v-else-if="!tm.list.length" class="tm-empty">
        <div class="tm-icbox"><Archive /></div>
        <h4>这个工作副本还没有快照</h4>
        <p>还原、删除未跟踪文件、处理冲突和更新之前，OpenSvn 会自动把会被改掉的本地内容存一份，出错时可以从这里恢复。</p>
      </div>
      <div v-else-if="!tm.shown.length" class="tm-empty q"><p>没有包含「{{ tm.query.trim() }}」的快照</p></div>
      <TransitionGroup v-else name="snap" tag="div">
        <template v-for="r in flat" :key="r.key">
          <div v-if="!r.s" class="tm-day">{{ r.day }}</div>
          <SnapRow v-else :s="r.s" />
        </template>
      </TransitionGroup>
    </div>

    <div class="tm-foot">
      <div class="tm-use-t">
        <span>已用 <b>{{ sizeText(tm.used) }}</b> / {{ quotaText }}</span>
        <span class="tm-keep">保留 {{ tm.retentionDays }} 天</span>
        <span class="tm-sp" />
        <Btn variant="ghost" size="xs" icon title="快照设置" @click="toSettings"><Settings /></Btn>
      </div>
      <div class="tm-use" role="progressbar" :aria-valuenow="Math.round(tm.usedRatio * 100)" aria-valuemin="0" aria-valuemax="100"><i :style="{ width: Math.max(tm.used ? 1 : 0, tm.usedRatio * 100) + '%' }" /></div>
    </div>
  </div>
</template>
