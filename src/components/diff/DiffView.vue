<script setup lang="ts">
import { t } from "../../i18n";
import { Bug, KeyRound, Undo2 } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DiffFile } from "../../api/types";
import { useVirtualRows } from "../../composables/useVirtualRows";
import DiffCode from "./DiffCode.vue";
import { H_HUNK, H_LINE, H_NOTE, inlineRows, placeRanges, sideRows, wrapLines, type DiffLocate, type InlineRow, type NoteRow, type SideRow } from "./rows";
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
  /** Draw spaces, tabs and line ends. */
  invisible?: boolean;
  /** New-file line numbers whose change was only whitespace and is hidden by the options: a small ring in the sign column. */
  ignored?: Set<number> | null;
  /** Working-copy diff of a modified text file: each place gets a "还原这一处" button. `why` set: the button is grey with this reason. */
  revert?: { rev: string; why?: string } | null;
  /** The place being reverted right now (fades out). */
  leaving?: number;
}>();
const emit = defineEmits<{ revert: [index: number] }>();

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

// ---- places ("一处"): runs of changed lines; the diff's own `changes` list must line up with them ----
const places = computed(() => (props.revert ? placeRanges(rows.value as never) : []));
const placesOk = computed(() => !!props.revert && places.value.length > 0 && places.value.length === (props.diff.changes?.length ?? -1));
const placeOfRow = computed(() => {
  const m = new Int32Array(rows.value.length).fill(-1);
  if (placesOk.value) places.value.forEach(([a, b], g) => m.fill(g, a, b + 1));
  return m;
});
const hoverG = ref(-1);
const curG = ref(-1);
/** The group whose disabled revert button was pressed; the text is read from `revert.why` so it follows the language. */
const tip = ref<number | null>(null);
let tipTimer = 0;
const activeG = computed(() => (curG.value >= 0 ? curG.value : hoverG.value));
function onOver(e: MouseEvent) {
  if (!placesOk.value) return;
  const el = (e.target as HTMLElement).closest<HTMLElement>("[data-g]");
  hoverG.value = el ? Number(el.dataset.g) : -1;
}
function leaveBody() {
  hoverG.value = -1;
}
function pressRevert(g: number) {
  if (props.revert?.why) {
    tip.value = g;
    window.clearTimeout(tipTimer);
    tipTimer = window.setTimeout(() => (tip.value = null), 4000);
    return;
  }
  emit("revert", g);
}
function moveCur(delta: number) {
  const n = places.value.length;
  if (!n) return;
  const next = curG.value < 0 ? (delta > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, curG.value + delta));
  curG.value = next;
  const el = scroller.value;
  const [a] = places.value[next];
  if (el) {
    const top = headH.value + offsets.value[a];
    if (top - 40 < el.scrollTop || top > el.scrollTop + el.clientHeight - 80) el.scrollTo({ top: Math.max(0, top - 80), behavior: document.documentElement.classList.contains("rm") ? "auto" : "smooth" });
  }
}
function onKey(e: KeyboardEvent) {
  if (!placesOk.value) return;
  if (e.altKey && !e.metaKey && !e.ctrlKey && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
    e.preventDefault();
    moveCur(e.key === "ArrowDown" ? 1 : -1);
  } else if (e.key === "Enter" && curG.value >= 0) {
    e.preventDefault();
    pressRevert(curG.value);
  } else if (e.key === "Escape" && curG.value >= 0) {
    e.preventDefault();
    e.stopPropagation();
    curG.value = -1;
  }
}
const btnTop = (g: number) => `${offsets.value[places.value[g][0]] + 3}px`;
/** Places that have rows on screen (their buttons are real buttons, so Tab reaches them). */
const shownPlaces = computed(() => {
  if (!placesOk.value) return [] as number[];
  const out: number[] = [];
  const { start, end } = range.value;
  places.value.forEach(([a, b], g) => {
    if (b >= start && a < end) out.push(g);
  });
  return out;
});
const rowCls = (idx: number) => {
  const g = placeOfRow.value[idx];
  if (g < 0) return undefined;
  return [{ "pl-on": g === activeG.value, "pl-cur": g === curG.value, "pl-out": g === props.leaving }];
};
const gAttr = (idx: number) => (placeOfRow.value[idx] >= 0 ? placeOfRow.value[idx] : undefined);
const eolOf = (cr?: boolean): "↵" | "␍↵" => (cr ? "␍↵" : "↵");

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
    curG.value = -1;
    hoverG.value = -1;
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

const SIGN = { ctx: " ", del: "−", add: "+" } as const;
function cls(k: string, mark: boolean, marked = false) {
  return ["dl", marked ? "dl-hit" : mark ? "conf-mark" : k === "ctx" ? "" : k];
}
const isHit = (i: number) => range.value.start + i === hit.value;
onBeforeUnmount(() => window.clearTimeout(tipTimer));
</script>

<template>
  <div ref="scroller" :class="['dv', mode, { compact, places: placesOk }]" :tabindex="locate || placesOk ? 0 : undefined" @scroll.passive="onScrollAll" @keydown="onKey">
    <div v-if="mode === 'split' && !compact" class="dv-heads">
      <div class="dcol-h">{{ baseLabel ?? t("基准") }}</div>
      <div class="dcol-h">{{ workLabel ?? t("工作副本") }}</div>
    </div>
    <div class="dv-stick" :style="{ top: headH + 'px' }">
      <div v-if="sticky" class="hunk"><span class="hk-n">{{ sticky.label }}</span><span v-if="sticky.ctx" class="hk-c">{{ sticky.ctx }}</span></div>
    </div>
    <div class="dv-body" :style="{ height: total + 'px' }" @mouseover="onOver" @mouseleave="leaveBody">
      <div class="dv-rows selectable" :style="{ transform: `translateY(${range.top}px)` }">
        <template v-if="mode === 'split'">
          <template v-for="(r, i) in (visible as (SideRow | NoteRow)[])" :key="range.start + i">
            <div v-if="r.t === 'hunk'" class="dv-row" :style="{ height: heightAt(i) }"><div class="hunk"><span class="hk-n">{{ r.label }}</span><span v-if="r.ctx" class="hk-c">{{ r.ctx }}</span></div></div>
            <div v-else-if="r.t === 'note'" class="dv-row note split">
              <div class="diff-pad" />
              <div :class="['diff-note', r.kind]"><KeyRound v-if="r.kind === 'secret'" class="ic xs" /><Bug v-else class="ic xs" /><span class="nt">{{ r.text }}</span></div>
            </div>
            <div v-else :class="['dv-row split', rowCls(range.start + i)]" :data-g="gAttr(range.start + i)" :style="{ height: heightAt(i) }">
              <div v-if="r.l" :class="cls(r.l.kind, r.l.mark)"><span class="ln">{{ r.l.no }}</span><span class="sign">{{ r.l.mark ? "!" : SIGN[r.l.kind] }}</span><span class="code"><DiffCode :segs="segs(r.l.text, r.l.pair)" :invisible="invisible" :eol="eolOf(r.l.cr)" /></span></div>
              <div v-else class="dl pad"><span class="ln" /><span class="sign" /><span class="code" /></div>
              <div v-if="r.r" :class="cls(r.r.kind, r.r.mark, isHit(i))"><span class="ln">{{ r.r.no }}</span><span class="sign"><i v-if="r.r.kind === 'ctx' && r.r.no != null && ignored?.has(r.r.no)" class="dp-ring" :title="t('这一行只改了空白，已忽略')" /><template v-else>{{ r.r.mark ? "!" : SIGN[r.r.kind] }}</template></span><span class="code"><DiffCode :segs="segs(r.r.text, r.r.pair)" :invisible="invisible" :eol="eolOf(r.r.cr)" /></span></div>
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
            <div v-else :class="['dv-row', rowCls(range.start + i)]" :data-g="gAttr(range.start + i)" :style="{ height: heightAt(i) }">
              <div :class="cls(r.line.kind, r.mark, isHit(i))">
                <span class="ln">{{ r.line.old_no }}</span><span class="ln">{{ r.line.new_no }}</span>
                <span class="sign"><i v-if="r.line.kind === 'ctx' && r.line.new_no != null && ignored?.has(r.line.new_no)" class="dp-ring" :title="t('这一行只改了空白，已忽略')" /><template v-else>{{ r.mark ? "!" : SIGN[r.line.kind] }}</template></span><span class="code"><DiffCode :segs="segs(r.line.text, r.pair)" :invisible="invisible" :eol="eolOf(r.line.cr)" /></span>
              </div>
            </div>
          </template>
        </template>
      </div>
      <template v-if="placesOk && revert">
        <button
          v-for="g in shownPlaces"
          :key="g"
          type="button"
          :class="['dp-hk', { show: g === activeG, kb: g === curG, dis: !!revert.why }]"
          :style="{ top: btnTop(g) }"
          :data-g="g"
          :aria-disabled="revert.why ? 'true' : undefined"
          :title="revert.why ? undefined : t('把这几行改回 {rev} 的样子', { rev: revert.rev })"
          @click.stop="pressRevert(g)"
        >
          <Undo2 class="ic xs" />{{ t('还原这一处') }}<kbd v-if="g === curG" class="dp-kbd">Enter</kbd>
        </button>
        <div v-if="tip !== null && revert?.why" class="dp-hk-tip" role="status" :style="{ top: `${offsets[places[tip][0]] + 32}px` }">{{ revert.why }}</div>
      </template>
    </div>
  </div>
</template>
