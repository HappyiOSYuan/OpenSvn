<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { DiffFile } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import { H_HUNK, H_LINE, inlineRows, sideRows, type InlineRow, type SideRow } from "./rows";

const props = defineProps<{
  diff: DiffFile;
  mode: "split" | "inline";
  /** Commit page preview: no column heads and no first hunk header. */
  compact?: boolean;
  baseLabel?: string;
  workLabel?: string;
}>();

const scroller = ref<HTMLElement | null>(null);

const rows = computed<(SideRow | InlineRow)[]>(() => {
  const all = props.mode === "split" ? sideRows(props.diff) : inlineRows(props.diff);
  return props.compact ? all.filter((r) => !(r.t === "hunk" && r.first)) : all;
});
const heights = computed(() => rows.value.map((r) => (r.t === "hunk" ? H_HUNK : H_LINE)));
const { range, total, onScroll } = useVirtualRows(heights, scroller);
const visible = computed(() => rows.value.slice(range.value.start, range.value.end));

watch(
  () => [props.diff, props.mode],
  () => {
    if (scroller.value) scroller.value.scrollTop = 0;
  },
);

const SIGN = { ctx: " ", del: "−", add: "+" } as const;
function cls(k: string, mark: boolean) {
  return ["dl", mark ? "conf-mark" : k === "ctx" ? "" : k];
}
</script>

<template>
  <div ref="scroller" :class="['dv', mode, { compact }]" @scroll.passive="onScroll">
    <div v-if="mode === 'split' && !compact" class="dv-heads">
      <div class="dcol-h">{{ baseLabel ?? "基准" }}</div>
      <div class="dcol-h">{{ workLabel ?? "工作副本" }}</div>
    </div>
    <div class="dv-body" :style="{ height: total + 'px' }">
      <div class="dv-rows selectable" :style="{ transform: `translateY(${range.top}px)` }">
        <template v-if="mode === 'split'">
          <template v-for="(r, i) in (visible as SideRow[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row split"><div class="hunk mono">{{ r.text }}</div><div class="hunk mono">{{ r.text }}</div></div>
            <div v-else class="dv-row split">
              <div v-if="r.l" :class="cls(r.l.kind, r.l.mark)"><span class="ln">{{ r.l.no }}</span><span class="code">{{ r.l.text }}</span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="code" /></div>
              <div v-if="r.r" :class="cls(r.r.kind, r.r.mark)"><span class="ln">{{ r.r.no }}</span><span class="code">{{ r.r.text }}</span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="code" /></div>
            </div>
          </template>
        </template>
        <template v-else>
          <template v-for="(r, i) in (visible as InlineRow[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row"><div class="hunk mono">{{ r.text }}</div></div>
            <div v-else class="dv-row">
              <div :class="cls(r.line.kind, r.mark)">
                <span class="ln">{{ r.line.old_no }}</span><span class="ln">{{ r.line.new_no }}</span>
                <span class="sign">{{ r.mark ? "!" : SIGN[r.line.kind] }}</span><span class="code">{{ r.line.text }}</span>
              </div>
            </div>
          </template>
        </template>
      </div>
    </div>
  </div>
</template>
