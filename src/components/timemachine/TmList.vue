<script setup lang="ts">
import { t } from "../../i18n";
import { Archive, RefreshCw, Search, Settings, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import type { SnapshotSummary } from "../../api/types";
import { useTmStore } from "../../stores/timemachine";
import DrawerTabs from "../stash/DrawerTabs.vue";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import SnapSkeleton from "./SnapSkeleton.vue";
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
/** The first read of the snapshot list is still running. */
const loadingFirst = computed(() => (tm.phase === "loading" || tm.phase === "idle") && !tm.list.length);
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
    <DrawerTabs />

    <div v-if="tm.list.length || loadingFirst" class="tm-search">
      <label :class="['field-in', { filled: tm.query }]">
        <Search class="ic sm" aria-hidden="true" />
        <input v-model="tm.query" data-autofocus type="text" :placeholder="t('按文件名筛选快照')" :aria-label="t('按文件名筛选快照')" :disabled="loadingFirst" />
        <button v-if="tm.query" type="button" class="ws-clr" :aria-label="t('清除筛选')" @click="tm.query = ''"><X class="ic xs" /></button>
      </label>
    </div>

    <div ref="scroller" class="tm-scroll" @keydown="onListKey">
      <template v-if="loadingFirst">
        <SnapSkeleton :rows="4" />
      </template>
      <div v-else-if="tm.phase === 'error'" class="tm-empty q">
        <p>{{ tm.loadError || t("没能读取快照") }}</p>
        <Btn variant="out" size="sm" @click="tm.reload()"><RefreshCw class="ic sm" />{{ t('重试') }}</Btn>
      </div>
      <div v-else-if="!tm.list.length" class="tm-empty">
        <div class="tm-icbox"><Archive /></div>
        <h4>{{ t('时光机里还没有东西') }}</h4>
        <p>{{ t('还原、删除、处理冲突、更新、撤销提交之前，OpenSvn 会自动存一份会被改掉的内容。出了错，在这里退回到操作之前。') }}</p>
      </div>
      <div v-else-if="!tm.shown.length" class="tm-empty q"><p>{{ t('没有包含「{trim}」的快照', { trim: tm.query.trim() }) }}</p></div>
      <TransitionGroup v-else name="snap" tag="div">
        <template v-for="r in flat" :key="r.key">
          <div v-if="!r.s" class="tm-day">{{ r.day }}</div>
          <SnapRow v-else :s="r.s" />
        </template>
      </TransitionGroup>
    </div>

    <div class="tm-foot">
      <div class="tm-use-t">
        <span>{{ t('已用') }} <Skeleton v-if="loadingFirst" :w="44" :h="10" class="tm-sk-use" /><b v-else>{{ sizeText(tm.used) }}</b> / {{ quotaText }}</span>
        <span class="tm-keep">{{ t('保留 {retentionDays} 天', { retentionDays: tm.retentionDays }) }}</span>
        <span class="tm-sp" />
        <Btn variant="ghost" size="xs" icon :title="t('时光机设置')" @click="toSettings"><Settings /></Btn>
      </div>
      <div class="tm-use" role="progressbar" :aria-valuenow="Math.round(tm.usedRatio * 100)" aria-valuemin="0" aria-valuemax="100"><i :style="{ width: Math.max(tm.used ? 1 : 0, tm.usedRatio * 100) + '%' }" /></div>
    </div>
  </div>
</template>
