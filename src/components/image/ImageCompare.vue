<script setup lang="ts">
import { t } from "../../i18n";
import {
  ArrowRight, ChevronDown, ChevronsLeftRight, ExternalLink, FileImage, FilePlus, Grid2x2, Pause, Play, SquareArrowOutUpRight, SquareDashed, TriangleAlert, ZoomIn, ZoomOut, Check,
} from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { runWithAuth } from "../../api/runWithAuth";
import { imageVersions, toCommandError, svnInfo } from "../../api/svn";
import type { ImageSide, ImageSource, ImageVersions } from "../../api/types";
import { openContextMenuAt } from "../../composables/useContextMenu";
import { useExtrasStore, type ImageMode, type ImageZoom } from "../../stores/extras";
import { usePodStore } from "../../stores/pod";
import { bytesOf, formatName, plain } from "../../utils/extras";
import { computeDiff, loadImage, rgbOf, SUBTLE, type Align } from "../../utils/imageDiff";
import { useOpenFileStore } from "../../stores/openFile";
import { absIn } from "../../utils/openCopy";
import { urlOf as repoUrl } from "../../utils/repo";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/extras.css";

const props = defineProps<{
  /** Working copy folder (needed for WORKING / BASE / revision sources). */
  path?: string;
  /** The file, relative to the working copy. */
  target?: string;
  name: string;
  left: ImageSource;
  right: ImageSource;
  leftLabel: string;
  rightLabel: string;
  /** The picture is new: there is nothing on the left to compare with. */
  svg?: boolean;
  /** Absolute path for "用默认程序打开" (the working file); empty when the file is not on this computer. */
  openAbs?: string;
}>();
/** SVG shows its source (the normal text diff) instead of the picture. */
const src = defineModel<boolean>("src");

const ex = useExtrasStore();
const pod = usePodStore();

const data = ref<ImageVersions | null>(null);
const err = ref("");
const busy = ref(false);
let seq = 0;

async function load() {
  const my = ++seq;
  busy.value = true;
  err.value = "";
  try {
    const r = await runWithAuth((c) => imageVersions({ path: props.path, target: props.target, left: plain(props.left), right: plain(props.right), credentials: c }));
    if (my !== seq) return;
    data.value = r;
    if (props.path && props.target && r.left.present && r.right.present) ex.imgChanged[`${props.path}\u0000${props.target}`] = r.formats_differ || r.left.width !== r.right.width || r.left.height !== r.right.height;
    await decode();
  } catch (e) {
    if (my !== seq) return;
    data.value = null;
    err.value = toCommandError(e).message.split("\n")[0];
  } finally {
    if (my === seq) busy.value = false;
  }
}

// ---- decoded pictures ----
const imgs = reactive<{ a: HTMLImageElement | null; b: HTMLImageElement | null }>({ a: null, b: null });
const urlOf = (s: ImageSide) => (s.present && s.previewable && s.base64 ? `data:${s.mime ?? "image/png"};base64,${s.base64}` : "");
const urlA = computed(() => (data.value ? urlOf(data.value.left) : ""));
const urlB = computed(() => (data.value ? urlOf(data.value.right) : ""));
async function decode() {
  imgs.a = imgs.b = null;
  const d = data.value;
  if (!d) return;
  try {
    const [a, b] = await Promise.all([urlA.value ? loadImage(urlA.value) : null, urlB.value ? loadImage(urlB.value) : null]);
    imgs.a = a;
    imgs.b = b;
  } catch {
    /* the <img> tags show nothing; the facts bar is still right */
  }
}

/** The size the file really has (the shown picture may be a shrunk one). */
const dimOf = (s: ImageSide | undefined, im: HTMLImageElement | null): { w: number; h: number } | null => {
  if (!s || !s.present) return null;
  const w = s.width ?? im?.naturalWidth ?? 0;
  const h = s.height ?? im?.naturalHeight ?? 0;
  return w && h ? { w, h } : null;
};
const A = computed(() => (data.value?.left.present ? data.value.left : null));
const B = computed(() => (data.value?.right.present ? data.value.right : null));
const dA = computed(() => dimOf(A.value ?? undefined, imgs.a));
const dB = computed(() => dimOf(B.value ?? undefined, imgs.b));
const one = computed(() => !!B.value && !A.value);
const gone = computed(() => !!A.value && !B.value);
/** Neither side can be shown here (PSD and the like): facts only. */
const noPreview = computed(() => {
  const d = data.value;
  if (!d) return false;
  const sides = [d.left, d.right].filter((s) => s.present);
  return sides.length > 0 && sides.some((s) => !s.previewable);
});
const noPreviewName = computed(() => {
  const s = B.value ?? A.value;
  return s ? formatName(s.format, props.name) : "";
});
const anyResized = computed(() => !!(A.value?.resized || B.value?.resized));
const mode = computed<ImageMode>(() => ex.img.mode);
const maxW = computed(() => Math.max(dA.value?.w ?? 0, dB.value?.w ?? 0, 1));
const maxH = computed(() => Math.max(dA.value?.h ?? 0, dB.value?.h ?? 0, 1));
const dimsDiffer = computed(() => !!dA.value && !!dB.value && (dA.value.w !== dB.value.w || dA.value.h !== dB.value.h));
const stack = computed(() => maxW.value / maxH.value > 1.8);
const pct = (a: number, b: number) => (a ? Math.round(((b - a) / a) * 100) : 0);

const MODES = [
  { value: "side", get label() { return t("并排"); } },
  { value: "slide", get label() { return t("滑块"); } },
  { value: "blink", get label() { return t("闪烁"); } },
  { value: "diff", get label() { return t("差异"); } },
];
const SRC_OPTS = [
  { value: "img", get label() { return t("图像"); } },
  { value: "src", get label() { return t("源码"); } },
];

// ---- layout: both pictures share one scale, so a size change is visible ----
const stageEl = ref<HTMLElement | null>(null);
const frameSize = reactive({ w: 600, h: 360 });
let ro: ResizeObserver | null = null;
function measure() {
  const el = stageEl.value?.querySelector<HTMLElement>(".ix-frame");
  if (el) {
    frameSize.w = el.clientWidth;
    frameSize.h = el.clientHeight;
  }
}
onMounted(() => {
  ro = new ResizeObserver(measure);
  watch(stageEl, (el) => {
    ro?.disconnect();
    if (el) {
      ro?.observe(el);
      void nextTick(measure);
    }
  }, { immediate: true, flush: "post" });
  window.addEventListener("keydown", onKey);
});
onBeforeUnmount(() => {
  ro?.disconnect();
  window.removeEventListener("keydown", onKey);
  stopBlink();
  seq++;
  diffSeq++;
});

const zoom = computed<ImageZoom>(() => ex.img.zoom);
const pan = reactive({ x: 0, y: 0 });
/** The box of one picture inside its frame, in pixels. */
function boxOf(w: number, h: number) {
  const fw = frameSize.w;
  const fh = frameSize.h;
  let k: number;
  if (zoom.value === "fit") k = Math.min((fw * 0.86) / maxW.value, (fh * 0.86) / maxH.value);
  else k = zoom.value;
  if (zoom.value === "fit") k = Math.min(k, 4); // small pictures may grow to fit, up to 4x
  const bw = Math.round(w * k);
  const bh = Math.round(h * k);
  return { width: `${bw}px`, height: `${bh}px`, transform: `translate(calc(-50% + ${pan.x}px), calc(-50% + ${pan.y}px))` };
}
const boxA = computed(() => boxOf(dA.value?.w ?? 1, dA.value?.h ?? 1));
const boxB = computed(() => boxOf(dB.value?.w ?? 1, dB.value?.h ?? 1));
const boxMax = computed(() => boxOf(maxW.value, maxH.value));
const zoomLabel = computed(() => (zoom.value === "fit" ? t("适合") : `${Math.round((zoom.value as number) * 100)}%`));
function stepZoom(d: 1 | -1) {
  const zs: ImageZoom[] = ["fit", 1, 2, 4];
  const i = zs.indexOf(zoom.value);
  ex.setImg({ zoom: zs[Math.max(0, Math.min(zs.length - 1, i + d))] });
  if (zoom.value === "fit") resetPan();
}
function resetPan() {
  pan.x = pan.y = 0;
}
function zoomMenu(e: MouseEvent) {
  openContextMenuAt(e.currentTarget as HTMLElement, () => [
    { label: t("适合窗口"), checked: zoom.value === "fit", run: () => (ex.setImg({ zoom: "fit" }), resetPan()) },
    { label: "100%", checked: zoom.value === 1, run: () => ex.setImg({ zoom: 1 }) },
    { label: "200%", checked: zoom.value === 2, run: () => ex.setImg({ zoom: 2 }) },
    { label: "400%", checked: zoom.value === 4, run: () => ex.setImg({ zoom: 4 }) },
  ]);
}
const BG_NAME = { get check() { return t("棋盘格"); }, get light() { return t("白色"); }, get dark() { return t("黑色"); } } as const;
function bgMenu(e: MouseEvent) {
  const set = (bg: "check" | "light" | "dark") => () => ex.setImg({ bg });
  openContextMenuAt(e.currentTarget as HTMLElement, () => [
    { label: t("棋盘格"), checked: ex.img.bg === "check", run: set("check") },
    { label: t("白色"), checked: ex.img.bg === "light", run: set("light") },
    { label: t("黑色"), checked: ex.img.bg === "dark", run: set("dark") },
  ]);
}
function alignMenu(e: MouseEvent) {
  const set = (align: Align) => () => ex.setImg({ align });
  openContextMenuAt(e.currentTarget as HTMLElement, () => [
    { label: t("居中对齐"), checked: ex.img.align === "c", run: set("c") },
    { label: t("左上对齐"), checked: ex.img.align === "tl", run: set("tl") },
    { label: t("缩放到一样大"), checked: ex.img.align === "fit", run: set("fit") },
  ]);
}
const ALIGN_NAME = { get c() { return t("居中对齐"); }, get tl() { return t("左上对齐"); }, get fit() { return t("缩放到一样大"); } } as const;

/** Where a picture sits inside the shared box of the stacked modes (percentages of the box). */
function lay(d: { w: number; h: number } | null) {
  if (!d) return {};
  const fit = ex.img.align === "fit";
  const w = fit ? 100 : (d.w / maxW.value) * 100;
  const h = fit ? 100 : (d.h / maxH.value) * 100;
  const l = ex.img.align === "c" && !fit ? (100 - w) / 2 : 0;
  const t = ex.img.align === "c" && !fit ? (100 - h) / 2 : 0;
  return { width: `${w}%`, height: `${h}%`, left: `${l}%`, top: `${t}%` };
}

// ---- pan (100%+): one drag moves both panes ----
const dragging = ref(false);
function onPanDown(e: PointerEvent) {
  if (zoom.value === "fit" || (mode.value === "slide" && !one.value)) return;
  const sx = e.clientX - pan.x;
  const sy = e.clientY - pan.y;
  dragging.value = true;
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const move = (ev: PointerEvent) => {
    pan.x = ev.clientX - sx;
    pan.y = ev.clientY - sy;
  };
  const up = () => {
    dragging.value = false;
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
}

// ---- cross hair on the other pane (side by side) ----
const hover = ref<[number, number] | null>(null);
function onSideMove(e: PointerEvent, which: "a" | "b") {
  const frame = e.currentTarget as HTMLElement;
  const box = frame.querySelector<HTMLElement>(".ix-box");
  if (!box) return;
  const r = box.getBoundingClientRect();
  const x = ((e.clientX - r.left) / r.width) * 100;
  const y = ((e.clientY - r.top) / r.height) * 100;
  hover.value = x >= 0 && x <= 100 && y >= 0 && y <= 100 ? [x, y] : null;
  hoverFrom.value = which;
}
const hoverFrom = ref<"a" | "b">("a");

// ---- slider ----
const pos = ref(50);
function slideSet(e: PointerEvent, el: HTMLElement) {
  const r = el.getBoundingClientRect();
  pos.value = Math.max(0, Math.min(100, ((e.clientX - r.left) / r.width) * 100));
}
const slideDrag = ref(false);
function onSlideDown(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement;
  if (zoom.value !== "fit" && !(e.target as HTMLElement).closest(".ix-split")) {
    onPanDown(e);
    return;
  }
  el.setPointerCapture(e.pointerId);
  slideDrag.value = true;
  slideSet(e, el);
  const move = (ev: PointerEvent) => slideSet(ev, el);
  const up = () => {
    slideDrag.value = false;
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
}
function onSplitKey(e: KeyboardEvent) {
  if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
    e.preventDefault();
    pos.value = Math.max(0, Math.min(100, pos.value + (e.key === "ArrowRight" ? 5 : -5)));
  }
}

// ---- blink ----
const showB = ref(true);
const playing = ref(false);
let blinkTimer = 0;
const reduced = () => document.documentElement.classList.contains("rm");
function stopBlink() {
  window.clearInterval(blinkTimer);
  blinkTimer = 0;
}
function startBlink() {
  stopBlink();
  if (!playing.value || reduced()) return;
  blinkTimer = window.setInterval(() => (showB.value = !showB.value), 500);
}
watch([playing, mode], () => {
  if (mode.value !== "blink") stopBlink();
  else startBlink();
});
function togglePlay() {
  playing.value = !playing.value;
  startBlink();
}

// ---- pixel diff ----
const diffCv = ref<HTMLElement | null>(null);
const diffInfo = ref<{ count: number; total: number } | null>(null);
const diffBusy = ref(false);
let diffSeq = 0;
async function runDiff() {
  const my = ++diffSeq;
  if (mode.value !== "diff" || !imgs.a || !imgs.b || !dA.value || !dB.value) return;
  diffBusy.value = true;
  await nextTick();
  const mark = rgbOf(getComputedStyle(document.documentElement).getPropertyValue("--ix-mag").trim() || "magenta");
  try {
    const r = await computeDiff({ img: imgs.a, ...dA.value }, { img: imgs.b, ...dB.value }, ex.img.align, ex.img.subtle ? SUBTLE : 0, mark, () => my !== diffSeq);
    if (!r || my !== diffSeq) return;
    diffInfo.value = { count: r.count, total: r.total };
    await nextTick();
    const host = diffCv.value;
    if (host) {
      host.replaceChildren(r.canvas);
    }
  } finally {
    if (my === diffSeq) diffBusy.value = false;
  }
}
watch([mode, () => imgs.a, () => imgs.b, () => ex.img.align, () => ex.img.subtle], () => void runDiff(), { flush: "post" });
const diffText = computed(() => {
  const d = diffInfo.value;
  if (!d) return "";
  if (d.count === 0) return t("没有不一样的像素");
  const p = (d.count / d.total) * 100;
  const count = d.count.toLocaleString("en-US");
  return p < 0.1 ? t("{count} 个像素不一样，占 不到 0.1%", { count }) : t("{count} 个像素不一样，占 {percent}%", { count, percent: p.toFixed(p < 10 ? 1 : 0) });
});

// ---- facts ----
const sizeChg = computed(() => {
  if (!A.value || !B.value) return null;
  const p = pct(A.value.size, B.value.size);
  return A.value.size === B.value.size ? null : { p: Math.abs(p), up: B.value.size > A.value.size };
});
const dimChg = computed(() => {
  if (!dA.value || !dB.value || !dimsDiffer.value) return null;
  return { up: dB.value.w > dA.value.w, p: Math.abs(pct(dA.value.w, dB.value.w)) };
});
const fmtA = computed(() => (A.value ? formatName(A.value.format, props.name) : ""));
const fmtB = computed(() => (B.value ? formatName(B.value.format, props.name) : ""));
const fmtChg = computed(() => !!A.value && !!B.value && A.value.format !== B.value.format);
const extName = computed(() => props.name.slice(props.name.lastIndexOf(".")));
const mismatch = computed(() => !!(B.value?.format_mismatch || A.value?.format_mismatch));

// ---- outside ----
/** The working file when it is here; otherwise a copy of the side shown (the old one when the file was deleted). */
async function openDefault() {
  const open = useOpenFileStore().open;
  if (props.openAbs) return open([{ name: props.name, local: props.openAbs }]);
  const side = data.value && !data.value.right.present ? props.left : props.right;
  if (typeof side === "object") return open([{ name: props.name, url: side.url, rev: side.rev ?? null }]);
  if (!props.path || !props.target) return;
  if (side === "WORKING") return open([{ name: props.name, local: absIn(props.path, props.target) }]);
  if (typeof side !== "number") return;
  try {
    const info = await svnInfo(props.path);
    await open([{ name: props.name, url: repoUrl(info.url, props.target), rev: side }]);
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: () => t("没能打开"), sub: toCommandError(e).message.split("\n")[0], persistent: true });
  }
}
async function setExternal() {
  window.location.hash = "#/settings?section=ext";
}

function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
  if (!(e.metaKey || e.ctrlKey)) return;
  if (e.key === "=" || e.key === "+") (e.preventDefault(), stepZoom(1));
  else if (e.key === "-") (e.preventDefault(), stepZoom(-1));
}

watch(() => [props.path, props.target, props.left, props.right], () => void load(), { deep: true });
onMounted(() => void load());
const swap = ref(0);
watch(mode, () => {
  swap.value++;
  void nextTick(measure);
});
const modeModel = computed({ get: () => ex.img.mode, set: (v: string) => ex.setImg({ mode: v as ImageMode }) });
const srcModel = computed({ get: () => (src.value ? "src" : "img"), set: (v: string) => { src.value = v === "src"; } });
const whichLabel = computed(() => (showB.value ? props.rightLabel : props.leftLabel));
</script>

<template>
  <div class="ix" :class="[`ix-${one ? 'single' : mode}`, { 'ix-none': noPreview }]">
    <div v-if="busy && !data" class="ix-sk"><Skeleton w="60%" h="18px" /><div class="ix-sk-in"><Skeleton w="100%" h="100%" shape="sq" /><Skeleton w="100%" h="100%" shape="sq" /></div></div>
    <div v-else-if="err" class="ix-err"><TriangleAlert class="ic" /><h4>{{ t('图片没能读出来') }}</h4><p>{{ err }}</p><Btn size="sm" variant="out" @click="load">{{ t('重试') }}</Btn></div>
    <template v-else-if="data">
      <div class="ix-tb">
        <span v-if="one" class="ix-one"><FilePlus class="ic" />{{ t('这次新增的图片，没有旧版本可比') }}</span>
        <span v-else-if="gone" class="ix-one"><FileImage class="ic" />{{ t('这张图片在这一边已经删除') }}</span>
        <Seg v-else-if="!noPreview && !(svg && src)" v-model="modeModel" :options="MODES" :aria-label="t('对比方式')" />
        <Seg v-if="svg" v-model="srcModel" :options="SRC_OPTS" :aria-label="t('图像或源码')" />
        <span class="sp"></span>
        <template v-if="!noPreview && !(svg && src)">
          <div class="ix-zoom" role="group" :aria-label="t('缩放')">
            <Btn size="xs" variant="ghost" icon :title="t('缩小')" @click="stepZoom(-1)"><ZoomOut class="ic" /></Btn>
            <button class="ix-zv" :title="t('缩放')" @click="zoomMenu">{{ zoomLabel }}</button>
            <Btn size="xs" variant="ghost" icon :title="t('放大')" @click="stepZoom(1)"><ZoomIn class="ic" /></Btn>
          </div>
          <Btn size="xs" variant="ghost" icon class="ix-bgb" :title="t('背景：{n}', { n: BG_NAME[ex.img.bg] })" @click="bgMenu"><Grid2x2 class="ic" /></Btn>
        </template>
      </div>

      <div class="ix-meta">
        <template v-if="one && B">
          <span class="ixf"><i>{{ t('新增') }}</i><b class="mono">{{ dB ? `${dB.w} × ${dB.h}` : "—" }}</b></span>
          <span class="ixf"><b>{{ fmtB }}</b></span>
          <span class="ixf"><b class="mono">{{ bytesOf(B.size) }}</b></span>
        </template>
        <template v-else-if="gone && A">
          <span class="ixf"><i>{{ t('删除前') }}</i><b class="mono">{{ dA ? `${dA.w} × ${dA.h}` : "—" }}</b></span>
          <span class="ixf"><b>{{ fmtA }}</b></span>
          <span class="ixf"><b class="mono">{{ bytesOf(A.size) }}</b></span>
        </template>
        <template v-else-if="A && B">
          <span v-if="dA && dB && !dimsDiffer" class="ixf"><i>{{ t('尺寸') }}</i><b class="mono">{{ dB.w }} × {{ dB.h }}</b><em>{{ t('没变') }}</em></span>
          <span v-else-if="dA && dB" class="ixf chg"><i>{{ t('尺寸') }}</i><span class="mono">{{ dA.w }} × {{ dA.h }}</span><span class="ix-ar"><ArrowRight class="ic" /></span><b class="mono">{{ dB.w }} × {{ dB.h }}</b><em v-if="dimChg">{{ dimChg.up ? t("放大") : t("缩小") }} {{ dimChg.p }}%</em></span>
          <span v-if="!sizeChg" class="ixf"><i>{{ t('文件大小') }}</i><b class="mono">{{ bytesOf(B.size) }}</b></span>
          <span v-else class="ixf chg"><i>{{ t('文件大小') }}</i><span class="mono">{{ bytesOf(A.size) }}</span><span class="ix-ar"><ArrowRight class="ic" /></span><b class="mono">{{ bytesOf(B.size) }}</b><em>{{ sizeChg.up ? t("大了") : t("小了") }} {{ sizeChg.p }}%</em></span>
          <span v-if="!fmtChg" class="ixf"><i>{{ t('格式') }}</i><b>{{ fmtB }}</b></span>
          <span v-else class="ixf warn" :title="t('扩展名还是 {extName}，文件内容已经是 {fmtB}', { extName, fmtB })"><i>{{ t('格式') }}</i><span>{{ fmtA }}</span><span class="ix-ar"><ArrowRight class="ic" /></span><b>{{ fmtB }}</b><TriangleAlert v-if="mismatch" class="ic" /><em v-if="mismatch">{{ t('扩展名没变') }}</em></span>
        </template>
        <span v-if="anyResized" class="ixf ix-shrunk">{{ t('已缩小显示') }}</span>
      </div>

      <!-- source of an SVG: the page shows the text diff itself -->
      <template v-if="svg && src"><slot name="source" /></template>

      <div v-else-if="noPreview" class="ix-nb">
        <div class="ic-box"><FileImage class="ic" /></div>
        <h4>{{ t('{noPreviewName}，不能在这里预览', { noPreviewName }) }}</h4>
        <p>{{ t('OpenSvn 能直接看 PNG、JPEG、GIF、WebP、SVG、BMP 和 ICO。{noPreviewName} 要用能打开它的软件比较；尺寸是从文件头里读出来的。', { noPreviewName }) }}</p>
        <div class="btns">
          <Btn size="sm" variant="ton" @click="setExternal"><SquareArrowOutUpRight class="ic" />{{ t('设置外部比较工具…') }}</Btn>
          <Btn size="sm" variant="out" @click="openDefault"><ExternalLink class="ic" />{{ t('用默认程序打开') }}</Btn>
        </div>
      </div>

      <!-- a single picture (new, or deleted) -->
      <div v-else-if="one || gone" ref="stageEl" class="ix-stage ixs-single" :class="{ swap: swap > 0 }">
        <div class="ix-frame" :class="[`bg-${ex.img.bg}`, { panx: zoom !== 'fit', dragging }]" @pointerdown="onPanDown">
          <span class="ix-box" :style="one ? boxB : boxA"><img :src="one ? urlB : urlA" alt="" draggable="false" /></span>
          <span class="ix-lab solo">{{ one ? rightLabel : leftLabel }}</span>
        </div>
      </div>

      <div v-else-if="mode === 'side'" ref="stageEl" :key="'side'" class="ix-stage ixs-side swap" :class="{ v: stack }">
        <div class="ix-pane">
          <div class="ix-ph"><span class="dot a"></span>{{ leftLabel }}<span class="mono">{{ dA?.w }} × {{ dA?.h }}</span></div>
          <div class="ix-frame" :class="[`bg-${ex.img.bg}`, { panx: zoom !== 'fit', dragging }]" @pointerdown="onPanDown" @pointermove="onSideMove($event, 'a')" @pointerleave="hover = null">
            <span class="ix-box" :style="boxA"><img :src="urlA" alt="" draggable="false" /><i class="ix-x" :hidden="!hover || hoverFrom !== 'b'" :style="hover ? { left: hover[0] + '%', top: hover[1] + '%' } : {}"></i></span>
          </div>
        </div>
        <div class="ix-pane">
          <div class="ix-ph"><span class="dot b"></span>{{ rightLabel }}<span class="mono">{{ dB?.w }} × {{ dB?.h }}</span></div>
          <div class="ix-frame" :class="[`bg-${ex.img.bg}`, { panx: zoom !== 'fit', dragging }]" @pointerdown="onPanDown" @pointermove="onSideMove($event, 'b')" @pointerleave="hover = null">
            <span class="ix-box" :style="boxB"><img :src="urlB" alt="" draggable="false" /><i class="ix-x" :hidden="!hover || hoverFrom !== 'a'" :style="hover ? { left: hover[0] + '%', top: hover[1] + '%' } : {}"></i></span>
          </div>
        </div>
      </div>

      <div v-else-if="mode === 'slide'" ref="stageEl" :key="'slide'" class="ix-stage ixs-stack swap">
        <div class="ix-frame" :class="`bg-${ex.img.bg}`">
          <div class="ix-stk slide" :class="{ drag: slideDrag }" :style="{ ...boxMax, '--pos': pos + '%' }" @pointerdown="onSlideDown">
            <span class="ix-l la" :style="lay(dA)"><img :src="urlA" alt="" draggable="false" /></span>
            <span class="ix-l lb" :style="lay(dB)"><img :src="urlB" alt="" draggable="false" /></span>
            <span class="ix-split" role="slider" :aria-label="t('分割线')" aria-valuemin="0" aria-valuemax="100" :aria-valuenow="Math.round(pos)" tabindex="0" @keydown="onSplitKey"><span class="kn"><ChevronsLeftRight class="ic" /></span></span>
            <span class="ix-lab a">{{ leftLabel }}</span><span class="ix-lab b">{{ rightLabel }}</span>
          </div>
          <button v-if="dimsDiffer" class="ix-pill ix-align" :title="t('两张图尺寸不同，换一种对齐方式')" @click="alignMenu"><SquareDashed class="ic" />{{ ALIGN_NAME[ex.img.align] }}<ChevronDown class="ic" /></button>
        </div>
      </div>

      <div v-else-if="mode === 'blink'" ref="stageEl" :key="'blink'" class="ix-stage ixs-stack swap">
        <div class="ix-frame" :class="[`bg-${ex.img.bg}`, showB ? 'show-b' : 'show-a']" @click="!playing && (showB = !showB)">
          <div class="ix-stk blink" :class="showB ? 'show-b' : 'show-a'" :style="boxMax">
            <span class="ix-l la" :style="lay(dA)"><img :src="urlA" alt="" draggable="false" /></span>
            <span class="ix-l lb" :style="lay(dB)"><img :src="urlB" alt="" draggable="false" /></span>
          </div>
          <div class="ix-pill ix-bk" @click.stop>
            <span class="ix-which"><span class="w a" v-show="!showB" style="display: inline-flex"><span class="dot a"></span>{{ leftLabel }}</span><span class="w b" v-show="showB" style="display: inline-flex"><span class="dot b"></span>{{ rightLabel }}</span></span>
            <span class="vs"></span>
            <Btn size="xs" variant="ghost" icon :title="playing ? t('暂停') : t('自动切换')" @click="togglePlay"><Pause v-if="playing" class="ic" /><Play v-else class="ic" /></Btn>
            <span class="muted">{{ playing && !reduced() ? t("每 0.5 秒换一次") : t("点图片手动切换") }}</span>
          </div>
          <button v-if="dimsDiffer" class="ix-pill ix-align" :title="t('两张图尺寸不同，换一种对齐方式')" @click.stop="alignMenu"><SquareDashed class="ic" />{{ ALIGN_NAME[ex.img.align] }}<ChevronDown class="ic" /></button>
        </div>
      </div>

      <div v-else ref="stageEl" :key="'diff'" class="ix-stage ixs-stack swap">
        <div class="ix-frame bg-dark ix-dframe" :class="{ panx: zoom !== 'fit', dragging }" @pointerdown="onPanDown">
          <div ref="diffCv" class="ix-dcv" :style="boxMax"></div>
          <div v-if="diffBusy && !diffInfo" class="ix-busy">{{ t('正在比较像素…') }}</div>
          <div class="ix-pill ix-lg">
            <i class="sw"></i>{{ t('洋红色是两边不一样的像素') }}
            <span class="vs"></span>
            <span v-if="diffText" class="muted">{{ diffText }}</span>
            <span class="vs"></span>
            <label class="exck" @click.prevent="ex.setImg({ subtle: !ex.img.subtle })">
              <span class="ix-chk" :class="{ on: ex.img.subtle }"><Check v-if="ex.img.subtle" class="ic" /></span>{{ t('忽略细微差别') }}
            </label>
          </div>
          <button v-if="dimsDiffer" class="ix-pill ix-align" :title="t('两张图尺寸不同，换一种对齐方式')" @click.stop="alignMenu"><SquareDashed class="ic" />{{ ALIGN_NAME[ex.img.align] }}<ChevronDown class="ic" /></button>
        </div>
      </div>
      <span v-if="zoom !== 'fit' && !noPreview && !(svg && src)" class="ix-zp">{{ mode === "side" && !one ? t("{zoom}，拖动平移，两边一起动", { zoom: zoomLabel }) : t("{zoom}，拖动平移", { zoom: zoomLabel }) }}</span>
      <span class="sr-only" aria-live="polite">{{ whichLabel }}</span>
    </template>
  </div>
</template>
