<script setup lang="ts">
import { Bug, KeyRound } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import type { DiffFile } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import { H_HUNK, H_LINE, H_NOTE, inlineRows, sideRows, type DiffLocate, type InlineRow, type NoteRow, type SideRow } from "./rows";

const props = defineProps<{
  diff: DiffFile;
  mode: "split" | "inline";
  /** Commit page preview: no column heads and no first hunk header. */
  compact?: boolean;
  baseLabel?: string;
  workLabel?: string;
  /** Mark one new-file line and show a note under it; scrolls there when it appears. */
  locate?: DiffLocate | null;
}>();

const scroller = ref<HTMLElement | null>(null);

type Row = SideRow | InlineRow | NoteRow;

/** Row of the new-file line to mark, -1 when this diff does not contain it. */
function hitIndex(all: (SideRow | InlineRow)[], line: number): number {
  return all.findIndex((r) => {
    if (r.t !== "line") return false;
    if ("line" in r) return r.line.kind !== "del" && r.line.new_no === line;
    return !!r.r && r.r.kind !== "del" && r.r.no === line;
  });
}

const placed = computed(() => {
  const all = props.mode === "split" ? sideRows(props.diff) : inlineRows(props.diff);
  const base = props.compact ? all.filter((r) => !(r.t === "hunk" && r.first)) : all;
  const at = props.locate ? hitIndex(base, props.locate.line) : -1;
  if (at < 0 || !props.locate) return { rows: base as Row[], hit: -1 };
  const rows: Row[] = [...base];
  rows.splice(at + 1, 0, { t: "note", kind: props.locate.kind, text: props.locate.text });
  return { rows, hit: at };
});
const rows = computed(() => placed.value.rows);
const hit = computed(() => placed.value.hit);
const heights = computed(() => rows.value.map((r) => (r.t === "hunk" ? H_HUNK : r.t === "note" ? H_NOTE : H_LINE)));
const { range, total, onScroll, offsets } = useVirtualRows(heights, scroller);
const visible = computed(() => rows.value.slice(range.value.start, range.value.end));

watch(
  () => [props.diff, props.mode],
  () => {
    if (scroller.value) scroller.value.scrollTop = 0;
  },
);

/** Bring the marked line to the middle of the view; the preview gets focus so it can be read with the keyboard. */
async function reveal() {
  const el = scroller.value;
  if (!el || hit.value < 0) return;
  await nextTick();
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const top = offsets.value[hit.value] + H_LINE / 2 - el.clientHeight / 2;
  el.scrollTo({ top: Math.max(0, top), behavior: reduce ? "auto" : "smooth" });
  el.focus({ preventScroll: true });
}
watch(() => [props.locate?.line, props.locate?.text, hit.value >= 0] as const, reveal, { immediate: true, flush: "post" });

const SIGN = { ctx: " ", del: "−", add: "+" } as const;
function cls(k: string, mark: boolean, marked = false) {
  return ["dl", marked ? "dl-hit" : mark ? "conf-mark" : k === "ctx" ? "" : k];
}
const isHit = (i: number) => range.value.start + i === hit.value;
</script>

<template>
  <div ref="scroller" :class="['dv', mode, { compact }]" :tabindex="locate ? 0 : undefined" @scroll.passive="onScroll">
    <div v-if="mode === 'split' && !compact" class="dv-heads">
      <div class="dcol-h">{{ baseLabel ?? "基准" }}</div>
      <div class="dcol-h">{{ workLabel ?? "工作副本" }}</div>
    </div>
    <div class="dv-body" :style="{ height: total + 'px' }">
      <div class="dv-rows selectable" :style="{ transform: `translateY(${range.top}px)` }">
        <template v-if="mode === 'split'">
          <template v-for="(r, i) in (visible as (SideRow | NoteRow)[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row split"><div class="hunk mono">{{ r.text }}</div><div class="hunk mono">{{ r.text }}</div></div>
            <div v-else-if="r.t === 'note'" class="dv-row note split">
              <div class="diff-pad" />
              <div :class="['diff-note', r.kind]"><KeyRound v-if="r.kind === 'secret'" class="ic xs" /><Bug v-else class="ic xs" /><span class="trunc">{{ r.text }}</span></div>
            </div>
            <div v-else class="dv-row split">
              <div v-if="r.l" :class="cls(r.l.kind, r.l.mark)"><span class="ln">{{ r.l.no }}</span><span class="code">{{ r.l.text }}</span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="code" /></div>
              <div v-if="r.r" :class="cls(r.r.kind, r.r.mark, isHit(i))"><span class="ln">{{ r.r.no }}</span><span class="code">{{ r.r.text }}</span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="code" /></div>
            </div>
          </template>
        </template>
        <template v-else>
          <template v-for="(r, i) in (visible as (InlineRow | NoteRow)[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row"><div class="hunk mono">{{ r.text }}</div></div>
            <div v-else-if="r.t === 'note'" class="dv-row note">
              <div :class="['diff-note', r.kind]"><KeyRound v-if="r.kind === 'secret'" class="ic xs" /><Bug v-else class="ic xs" /><span class="trunc">{{ r.text }}</span></div>
            </div>
            <div v-else class="dv-row">
              <div :class="cls(r.line.kind, r.mark, isHit(i))">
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
