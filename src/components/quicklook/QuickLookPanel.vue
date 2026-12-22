<script setup lang="ts">
import { t, clauses } from "../../i18n";
import { ExternalLink, FileCode, FileImage, FileQuestionMark, FileText, X } from "lucide-vue-next";
import { computed, onBeforeUnmount, watch } from "vue";
import { useExtrasStore } from "../../stores/extras";
import { bytesOf, extName, fileUrl } from "../../utils/extras";
import { langOf, segments } from "../diff/syntax";
import DiffCode from "../diff/DiffCode.vue";
import Btn from "../ui/Btn.vue";
import { dialogOpen } from "../ui/dialogStack";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/extras.css";

/** 快速查看的应用内面板（Windows 和其他平台）：macOS 用系统自己的快速查看，不走这里。 */
const ex = useExtrasStore();
const q = computed(() => ex.ql);
const item = computed(() => q.value.items[q.value.index]);
const pv = computed(() => q.value.preview);

const TYPE: Record<string, string> = { get java() { return t("Java 源文件"); }, get ts() { return t("TypeScript 文件"); }, get js() { return t("JavaScript 文件"); }, get vue() { return t("Vue 组件"); }, get rs() { return t("Rust 源文件"); }, get py() { return t("Python 脚本"); }, get xml() { return t("XML 文件"); }, get yml() { return t("YAML 配置"); }, get yaml() { return t("YAML 配置"); }, get json() { return t("JSON 文件"); }, get md() { return t("Markdown 文档"); }, get txt() { return t("文本"); }, get css() { return t("样式表"); }, get html() { return t("HTML 文件"); }, get sh() { return t("Shell 脚本"); }, get pdf() { return t("PDF 文档"); }, get png() { return t("PNG 图片"); }, get jpg() { return t("JPEG 图片"); }, get jpeg() { return t("JPEG 图片"); }, get gif() { return t("GIF 图片"); }, get webp() { return t("WebP 图片"); }, get svg() { return t("SVG 图片"); }, get bmp() { return t("BMP 图片"); }, get xlsx() { return t("Excel 表格"); }, get docx() { return t("Word 文档"); }, get psd() { return t("Photoshop 文档"); }, get zip() { return t("压缩包"); } };
const kindText = computed(() => {
  const n = item.value?.name ?? "";
  const e = extName(n);
  return TYPE[e] ?? (e ? t("{toUpperCase} 文件", { toUpperCase: e.toUpperCase() }) : t("文件"));
});
const lines = computed(() => {
  const t = pv.value?.kind === "text" ? pv.value.text : null;
  if (t == null) return [];
  const lang = langOf(item.value?.name ?? "");
  const all = t.replace(/\r\n/g, "\n").split("\n");
  if (all.length > 1 && all[all.length - 1] === "") all.pop();
  return all.slice(0, 3000).map((x, i) => ({ n: i + 1, segs: segments(x, lang) }));
});
const lineNote = computed(() => (pv.value?.kind === "text" && pv.value.truncated ? t("文件很长，只显示开头的一部分") : ""));
const meta = computed(() => {
  const p = pv.value;
  if (!p) return kindText.value;
  const lc = p.kind === "text" && p.text != null && !p.truncated ? t("，{n} 行", { n: lines.value.length }) : "";
  return clauses([`${kindText.value}${lc}`, bytesOf(p.size)]);
});
const icon = computed(() => (pv.value?.kind === "image" ? FileImage : pv.value?.kind === "pdf" ? FileText : pv.value?.kind === "other" ? FileQuestionMark : FileCode));

function onKey(e: KeyboardEvent) {
  if (!q.value.open || dialogOpen()) return;
  const stop = () => (e.preventDefault(), e.stopPropagation());
  if (e.key === " " || e.key === "Escape") (stop(), ex.quickLookClose());
  else if (e.key === "ArrowDown" || e.key === "ArrowRight") (stop(), ex.quickLookStep(1));
  else if (e.key === "ArrowUp" || e.key === "ArrowLeft") (stop(), ex.quickLookStep(-1));
}
watch(() => q.value.open, (o) => {
  if (o) window.addEventListener("keydown", onKey, true);
  else window.removeEventListener("keydown", onKey, true);
}, { immediate: true });
onBeforeUnmount(() => window.removeEventListener("keydown", onKey, true));
</script>

<template>
  <Transition name="ql">
    <div v-if="q.open && item" class="ql-root" @mousedown.self="ex.quickLookClose()">
      <section class="ql" role="dialog" :aria-label="t('快速查看')" :aria-describedby="'ql-meta'">
        <div class="ql-h">
          <span class="tile"><component :is="icon" class="ic" /></span>
          <div class="t">
            <div class="fn">{{ item.name }}</div>
            <div id="ql-meta" class="fk">{{ meta }}<span class="src">{{ item.source }}</span></div>
          </div>
          <Btn size="sm" variant="out" :title="t('用默认程序打开')" @click="ex.openDefault(item)"><ExternalLink class="ic sm" /><span class="ql-wl">{{ t('用默认程序打开') }}</span></Btn>
          <Btn size="sm" variant="ghost" icon :title="t('关闭（空格 / Esc）')" :aria-label="t('关闭')" @click="ex.quickLookClose()"><X class="ic" /></Btn>
        </div>
        <div :key="`${q.index}`" :class="['ql-b', q.dir === 'dn' ? 'sw-dn' : q.dir === 'up' ? 'sw-up' : '']">
          <div v-if="q.loading" class="ql-load"><Skeleton v-for="w in ['40%', '66%', '52%', '74%', '30%', '58%']" :key="w" :w="w" :h="12" /></div>
          <div v-else-if="q.error" class="ql-none"><div class="ic-box"><FileQuestionMark class="ic" /></div><h4>{{ t('没能读出这个文件') }}</h4><p>{{ q.error }}</p></div>
          <div v-else-if="pv?.kind === 'text'" class="ql-code" tabindex="0">
            <div v-for="l in lines" :key="l.n" class="pl"><span class="g">{{ l.n }}</span><span class="c"><DiffCode :segs="l.segs" /></span></div>
            <div v-if="lineNote" class="more">{{ lineNote }}</div>
          </div>
          <div v-else-if="pv?.kind === 'image'" class="ql-img bg-check"><img :src="fileUrl(pv.path)" :alt="item.name" /></div>
          <div v-else-if="pv?.kind === 'pdf'" class="ql-pdf"><embed :src="fileUrl(pv.path)" type="application/pdf" /></div>
          <div v-else class="ql-none"><div class="ic-box"><FileQuestionMark class="ic" /></div><h4>{{ t('{kindText}不能在这里预览', { kindText }) }}</h4><p>{{ t('用能打开它的软件看。') }}</p><Btn size="sm" variant="out" @click="ex.openDefault(item)"><ExternalLink class="ic sm" />{{ t('用默认程序打开') }}</Btn></div>
        </div>
        <div class="ql-f">
          <span><kbd>↑</kbd><kbd>↓</kbd> {{ t('换文件') }}</span>
          <span><kbd>{{ t('空格') }}</kbd> {{ t('关闭') }}</span>
          <span class="sp"></span>
          <span class="pos">{{ q.index + 1 }} / {{ q.items.length }}</span>
        </div>
      </section>
    </div>
  </Transition>
</template>
