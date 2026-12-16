<script setup lang="ts">
import { computed, ref } from "vue";
import type { BlameLine } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import { authorTone, shortDate } from "../../utils/format";

const props = defineProps<{ lines: BlameLine[]; highlight?: number | null }>();
const emit = defineEmits<{ jump: [revision: number] }>();

const ROW = 24;
const scroller = ref<HTMLElement | null>(null);

interface Row {
  line: BlameLine;
  start: boolean;
  band: boolean;
}
/** Consecutive lines of one revision form a block; only its first row shows revision, author, date. */
const rows = computed<Row[]>(() => {
  let band = true;
  let prev: number | null | undefined = undefined;
  return props.lines.map((line, i) => {
    const start = i === 0 || line.revision !== prev;
    if (start && i > 0) band = !band;
    prev = line.revision;
    return { line, start, band };
  });
});
const heights = computed(() => rows.value.map(() => ROW));
const { range, total, onScroll } = useVirtualRows(heights, scroller);
const visible = computed(() => rows.value.slice(range.value.start, range.value.end));
</script>

<template>
  <div ref="scroller" class="blame selectable" @scroll.passive="onScroll">
    <div :style="{ height: total + 'px', position: 'relative' }">
      <div class="dv-rows" :style="{ transform: `translateY(${range.top}px)` }">
        <div
          v-for="(r, i) in visible"
          :key="range.start + i"
          :class="['brow', { start: r.start, band: r.band, hl: highlight != null && r.line.revision === highlight }]"
        >
          <template v-if="r.start">
            <button v-if="r.line.revision != null" type="button" class="b-rev mono" :title="`跳到 r${r.line.revision}`" @click="emit('jump', r.line.revision!)">r{{ r.line.revision }}</button>
            <span v-else class="b-rev mono muted">本地</span>
            <span v-if="r.line.author" :class="['who', `t-${authorTone(r.line.author)}`]">{{ r.line.author }}</span><span v-else />
            <span class="b-date mono">{{ shortDate(r.line.date) }}</span>
          </template>
          <template v-else><span /><span /><span /></template>
          <span class="ln">{{ r.line.line }}</span>
          <span class="code">{{ r.line.text }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
