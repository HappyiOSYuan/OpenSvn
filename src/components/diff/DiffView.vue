<script setup lang="ts">
import { Bug, KeyRound } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DiffFile } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import { H_HUNK, H_LINE, H_NOTE, inlineRows, sideRows, wrapLines, type DiffLocate, type InlineRow, type NoteRow, type SideRow } from "./rows";
import { langOf, segments, type Seg } from "./syntax";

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

// ---- size: code wraps, so a row's height follows its text (monospace: columns = width / character width) ----
const width = ref(800);
const charW = ref(7.2);
const headH = computed(() => (props.mode === "split" && !props.compact ? 30 : 0));
const cols = computed(() => {
  const code = props.mode === "split" ? width.value / 2 - 54 - 12 : width.value - 104 - 12;
  return Math.max(16, Math.floor(code / charW.value));
});
/** The note wraps instead of truncating: estimate its lines (CJK 12px, others 6.6px per character) from the room the row has. */
function noteHeight(text: string): number {
  const room = Math.max(120, (props.mode === "split" ? width.value / 2 : width.value) - 60 - 12 - 20 - 22);
  let w = 0;
  for (const ch of text) w += ch.charCodeAt(0) > 0x2e80 ? 12 : 6.6;
  const lines = Math.max(1, Math.ceil(w / room));
  return lines === 1 ? H_NOTE : 10 + 17 * lines + 8;
}
const heights = computed(() =>
  rows.value.map((r) => {
    if (r.t === "hunk") return H_HUNK;
    if (r.t === "note") return noteHeight(r.text);
    if ("line" in r) return H_LINE * wrapLines(r.line.text, cols.value);
    return H_LINE * Math.max(r.l ? wrapLines(r.l.text, cols.value) : 1, r.r ? wrapLines(r.r.text, cols.value) : 1);
  }),
);
const { range, total, onScroll, offsets } = useVirtualRows(heights, scroller);
const visible = computed(() => rows.value.slice(range.value.start, range.value.end));
const heightAt = (i: number) => heights.value[range.value.start + i] + "px";

const scrollTop = ref(0);
function onScrollAll() {
  scrollTop.value = scroller.value?.scrollTop ?? 0;
  onScroll();
}
/** The hunk header that has scrolled out of the top: it stays pinned until the next hunk takes over. */
const sticky = computed(() => {
  if (props.compact) return null;
  let found: Row | null = null;
  const o = offsets.value;
  for (let i = 0; i < rows.value.length; i++) {
    if (o[i] >= scrollTop.value) break;
    if (rows.value[i].t === "hunk") found = rows.value[i];
  }
  return found as Extract<Row, { t: "hunk" }> | null;
});

let ro: ResizeObserver | null = null;
function measure() {
  const el = scroller.value;
  if (!el) return;
  width.value = el.clientWidth || width.value;
  const ctx = document.createElement("canvas").getContext("2d");
  if (ctx) {
    const cs = getComputedStyle(el);
    ctx.font = `${cs.fontSize} ${cs.fontFamily}`;
    const w = ctx.measureText("M".repeat(20)).width / 20;
    if (w > 3) charW.value = w;
  }
}
onMounted(() => {
  measure();
  if (scroller.value && typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(measure);
    ro.observe(scroller.value);
  }
});
onBeforeUnmount(() => ro?.disconnect());

watch(
  () => [props.diff, props.mode],
  () => {
    segCache.clear();
    if (scroller.value) scroller.value.scrollTop = 0;
    scrollTop.value = 0;
  },
);

/** Bring the marked line to the middle of the view; the preview gets focus so it can be read with the keyboard. */
async function reveal() {
  const el = scroller.value;
  if (!el || hit.value < 0) return;
  await nextTick();
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches || document.documentElement.classList.contains("rm");
  const top = headH.value + offsets.value[hit.value] + H_LINE / 2 - el.clientHeight / 2;
  el.scrollTo({ top: Math.max(0, top), behavior: reduce ? "auto" : "smooth" });
  el.focus({ preventScroll: true });
}
watch(() => [props.locate?.line, props.locate?.text, hit.value >= 0] as const, reveal, { immediate: true, flush: "post" });

// ---- cell content: syntax color + word-level highlight, computed for visible rows only ----
const lang = computed(() => langOf(props.diff.path));
const segCache = new Map<string, Seg[]>();
function segs(text: string, pair?: string): Seg[] {
  const key = `${text}\u0000${pair ?? ""}`;
  let v = segCache.get(key);
  if (!v) {
    if (segCache.size > 4000) segCache.clear();
    v = segments(text, lang.value, pair);
    segCache.set(key, v);
  }
  return v;
}
const segCls = (g: Seg) => [g.k && `syn-${g.k}`, g.w && "w"];

const SIGN = { ctx: " ", del: "−", add: "+" } as const;
function cls(k: string, mark: boolean, marked = false) {
  return ["dl", marked ? "dl-hit" : mark ? "conf-mark" : k === "ctx" ? "" : k];
}
const isHit = (i: number) => range.value.start + i === hit.value;
</script>

<template>
  <div ref="scroller" :class="['dv', mode, { compact }]" :tabindex="locate ? 0 : undefined" @scroll.passive="onScrollAll">
    <div v-if="mode === 'split' && !compact" class="dv-heads">
      <div class="dcol-h">{{ baseLabel ?? "基准" }}</div>
      <div class="dcol-h">{{ workLabel ?? "工作副本" }}</div>
    </div>
    <div class="dv-stick" :style="{ top: headH + 'px' }">
      <div v-if="sticky" class="hunk"><span class="hk-n">{{ sticky.label }}</span><span v-if="sticky.ctx" class="hk-c">{{ sticky.ctx }}</span></div>
    </div>
    <div class="dv-body" :style="{ height: total + 'px' }">
      <div class="dv-rows selectable" :style="{ transform: `translateY(${range.top}px)` }">
        <template v-if="mode === 'split'">
          <template v-for="(r, i) in (visible as (SideRow | NoteRow)[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row" :style="{ height: heightAt(i) }"><div class="hunk"><span class="hk-n">{{ r.label }}</span><span v-if="r.ctx" class="hk-c">{{ r.ctx }}</span></div></div>
            <div v-else-if="r.t === 'note'" class="dv-row note split">
              <div class="diff-pad" />
              <div :class="['diff-note', r.kind]"><KeyRound v-if="r.kind === 'secret'" class="ic xs" /><Bug v-else class="ic xs" /><span class="nt">{{ r.text }}</span></div>
            </div>
            <div v-else class="dv-row split" :style="{ height: heightAt(i) }">
              <div v-if="r.l" :class="cls(r.l.kind, r.l.mark)"><span class="ln">{{ r.l.no }}</span><span class="sign">{{ r.l.mark ? "!" : SIGN[r.l.kind] }}</span><span class="code"><span v-for="(g, j) in segs(r.l.text, r.l.pair)" :key="j" :class="segCls(g)">{{ g.t }}</span></span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="sign" /><span class="code" /></div>
              <div v-if="r.r" :class="cls(r.r.kind, r.r.mark, isHit(i))"><span class="ln">{{ r.r.no }}</span><span class="sign">{{ r.r.mark ? "!" : SIGN[r.r.kind] }}</span><span class="code"><span v-for="(g, j) in segs(r.r.text, r.r.pair)" :key="j" :class="segCls(g)">{{ g.t }}</span></span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="sign" /><span class="code" /></div>
            </div>
          </template>
        </template>
        <template v-else>
          <template v-for="(r, i) in (visible as (InlineRow | NoteRow)[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row" :style="{ height: heightAt(i) }"><div class="hunk"><span class="hk-n">{{ r.label }}</span><span v-if="r.ctx" class="hk-c">{{ r.ctx }}</span></div></div>
            <div v-else-if="r.t === 'note'" class="dv-row note">
              <div :class="['diff-note', r.kind]"><KeyRound v-if="r.kind === 'secret'" class="ic xs" /><Bug v-else class="ic xs" /><span class="nt">{{ r.text }}</span></div>
            </div>
            <div v-else class="dv-row" :style="{ height: heightAt(i) }">
              <div :class="cls(r.line.kind, r.mark, isHit(i))">
                <span class="ln">{{ r.line.old_no }}</span><span class="ln">{{ r.line.new_no }}</span>
                <span class="sign">{{ r.mark ? "!" : SIGN[r.line.kind] }}</span><span class="code"><span v-for="(g, j) in segs(r.line.text, r.pair)" :key="j" :class="segCls(g)">{{ g.t }}</span></span>
              </div>
            </div>
          </template>
        </template>
      </div>
    </div>
  </div>
</template>
