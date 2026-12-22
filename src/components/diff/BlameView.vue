<script setup lang="ts">
import { t } from "../../i18n";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { BlameLine } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import "../../styles/history.css";

const props = defineProps<{ lines: BlameLine[]; highlight?: number | null }>();
const emit = defineEmits<{ jump: [revision: number] }>();

const ROW = 20;
const scroller = ref<HTMLElement | null>(null);

/** 进入时「修订号 + 作者」列从左向右展开一次（240ms ease-out，错开 6ms，前 20 行）；滚动时不再重放。 */
const intro = ref(true);
let introTimer = 0;
onMounted(() => (introTimer = window.setTimeout(() => (intro.value = false), 700)));
onBeforeUnmount(() => window.clearTimeout(introTimer));

interface Row {
  line: BlameLine;
  start: boolean;
  heat: number;
}
/** 热度条：越新越深。本地未提交的行最深。 */
const rows = computed<Row[]>(() => {
  const revs = props.lines.map((l) => l.revision).filter((r): r is number => r != null);
  const newest = revs.length ? Math.max(...revs) : 0;
  const oldest = revs.length ? Math.min(...revs) : 0;
  const span = Math.max(20, newest - oldest + 4);
  let prev: number | null | undefined = undefined;
  return props.lines.map((line, i) => {
    const start = i === 0 || line.revision !== prev;
    prev = line.revision;
    const heat = line.revision == null ? 1 : Math.max(0.14, 1 - (newest - line.revision) / span);
    return { line, start, heat };
  });
});
const heights = computed(() => rows.value.map(() => ROW));
const { range, total, onScroll } = useVirtualRows(heights, scroller);
const visible = computed(() => rows.value.slice(range.value.start, range.value.end));
</script>

<template>
  <div ref="scroller" :class="['h2-blame selectable', { intro }]" @scroll.passive="onScroll">
    <div :style="{ height: total + 'px', position: 'relative' }">
      <div class="dv-rows" :style="{ transform: `translateY(${range.top}px)` }">
        <div v-for="(r, i) in visible" :key="range.start + i" :class="['h2-bl', { first: r.start, hl: highlight != null && r.line.revision === highlight }]">
          <span class="h2-heat" :style="{ opacity: r.heat.toFixed(2) }" />
          <span class="h2-bwho" :style="{ animationDelay: `${Math.min(range.start + i, 20) * 6}ms` }">
            <template v-if="r.start">
              <button v-if="r.line.revision != null" type="button" class="h2-brev" :title="t('回到 r{revision} 的提交', { revision: r.line.revision })" @click="emit('jump', r.line.revision!)">r{{ r.line.revision }}</button>
              <span v-else class="h2-brev local">{{ t('本地') }}</span>
              <span v-if="r.line.author" class="h2-bauth">{{ r.line.author }}</span>
            </template>
          </span>
          <span class="h2-bln">{{ r.line.line }}</span>
          <span class="h2-bcode">{{ r.line.text || " " }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
