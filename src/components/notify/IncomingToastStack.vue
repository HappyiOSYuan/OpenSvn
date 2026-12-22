<script setup lang="ts">
import { ArrowDownToLine, ChevronDown, ChevronUp, Eye, FolderGit2, GitBranch, Tag, TriangleAlert, X } from "lucide-vue-next";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import type { IncomingItem } from "../../api/notifyTypes";
import { useIncomingStore } from "../../stores/incoming";
import { usePodStore } from "../../stores/pod";
import { useSettingsStore } from "../../stores/settings";
import { useWorkspaceStore } from "../../stores/workspace";
import { relativeDateTime, t } from "../../i18n";
import Btn from "../ui/Btn.vue";
import "../../styles/notify.css";

/**
 * 窗口在前台时的新提交轻提示（右上角，非模态，不抢焦点）。1–2 个仓库直接叠放，8 秒后收起（悬停或焦点在里面时暂停）；
 * 3 个及以上是一张主卡加折叠汇总条，等用户处理。
 */
const nc = useIncomingStore();
const pod = usePodStore();
const ws = useWorkspaceStore();
const settings = useSettingsStore();

const folded = computed(() => nc.items.length > 2);
const cards = computed(() => (folded.value ? nc.items.slice(0, 1) : nc.items));
const rest = computed(() => (folded.value ? nc.items.slice(1) : []));
const total = (list: IncomingItem[]) => list.reduce((n, i) => n + i.count, 0);
const unfolded = ref(false);
watch(folded, (f) => !f && (unfolded.value = false));

const nameOf = (i: IncomingItem) => ws.list.find((w) => w.path === i.path)?.name ?? i.name;
function tile(i: IncomingItem) {
  const { h, sc } = settings.hueOf(i.path);
  return { "--wh": String(h), "--wsc": String(sc) };
}
function iconOf(i: IncomingItem) {
  const b = ws.list.find((w) => w.path === i.path)?.branch;
  return b?.startsWith("tags") ? Tag : b?.startsWith("branches") ? GitBranch : FolderGit2;
}
const fileName = (p: string) => p.split("/").pop() ?? p;
const overlapText = (i: IncomingItem) => (i.overlap.length > 1 ? t("涉及你改过的 {file} 等 {n} 个文件", { file: fileName(i.overlap[0]), n: i.overlap.length }) : t("涉及你改过的 {file}", { file: fileName(i.overlap[0]) }));
const line = (i: IncomingItem) => (i.message.trim() ? t("{author}：{message}", { author: i.author, message: i.message.trim() }) : t("{author} 提交了 r{revision}（无提交说明）", { author: i.author, revision: i.revision }));

// ---- 8 秒后收起 ----
const hovered = ref(false);
const focused = ref(false);
let timer = 0;
watch(
  () => [nc.items.map((i) => `${i.key}:${i.revision}`).join(), hovered.value || focused.value] as const,
  ([, held]) => {
    window.clearTimeout(timer);
    if (!held && nc.items.length && !folded.value && !pod.frozen) timer = window.setTimeout(nc.clear, 8000);
  },
);
// 移除元素时不会触发 mouseleave / focusout
watch(
  () => nc.items.length,
  (n) => !n && ((hovered.value = false), (focused.value = false)),
);
onBeforeUnmount(() => window.clearTimeout(timer));
</script>

<template>
  <div :class="['nc-stack', { drawer: pod.drawerOpen }]" role="status" aria-live="polite" @mouseenter="hovered = true" @mouseleave="hovered = false" @focusin="focused = true" @focusout="focused = false">
    <TransitionGroup name="nc">
      <div v-for="i in cards" :key="i.key" class="nc-card">
        <div class="nc-top">
          <span class="nc-tile" :style="tile(i)"><component :is="iconOf(i)" /></span>
          <span class="nc-repo" :title="nameOf(i)">{{ nameOf(i) }}</span>
          <span class="nc-cnt"><ArrowDownToLine />{{ t("{n} 个新提交", { n: i.count }) }}</span>
          <Btn variant="ghost" size="xs" icon :title="t('忽略')" :aria-label="t('忽略提醒')" @click="nc.dismiss(i.key)"><X /></Btn>
        </div>
        <div class="nc-body">
          <div class="nc-who">
            <span class="nc-author">{{ i.author }}</span>
            <span class="nc-rev">r{{ i.revision }}</span>
            <span class="nc-time">{{ relativeDateTime(i.date) }}</span>
          </div>
          <p :class="['nc-msg', { empty: !i.message.trim() }]" :title="i.message.trim() || t('无提交说明')">{{ i.message.trim() || t("无提交说明") }}</p>
          <div v-if="i.overlap.length" class="nc-overlap" :title="i.overlap.join('\n')"><TriangleAlert /><span>{{ overlapText(i) }}</span></div>
        </div>
        <div class="nc-foot">
          <span v-if="i.count > 1" class="nc-hint">{{ t("显示最新一条") }}</span>
          <Btn variant="out" size="sm" @click="nc.view(i.path, i.revision)"><Eye />{{ t("查看") }}</Btn>
          <Btn variant="primary" size="sm" @click="nc.update(i)"><ArrowDownToLine />{{ t("更新") }}</Btn>
        </div>
      </div>
      <div v-if="folded" key="fold" class="nc-fold">
        <div class="nc-fold-bar">
          <span class="nc-dots"><i v-for="r in rest.slice(0, 4)" :key="r.key" :style="tile(r)" /></span>
          <span class="nc-fold-t" :title="t('另外 {copies} 个工作副本，共 {n} 个新提交', { copies: rest.length, n: total(rest) })">{{ t("另外 {copies} 个工作副本，共 {n} 个新提交", { copies: rest.length, n: total(rest) }) }}</span>
          <Btn variant="link" size="sm" :aria-expanded="unfolded" @click="unfolded = !unfolded">{{ unfolded ? t("收起") : t("展开") }}<ChevronUp v-if="unfolded" /><ChevronDown v-else /></Btn>
        </div>
        <template v-if="unfolded">
          <div class="nc-fold-list">
            <div v-for="r in rest" :key="r.key" class="nc-fold-item">
              <span class="nc-tile" :style="tile(r)"><component :is="iconOf(r)" /></span>
              <div class="nc-fold-info">
                <div class="nc-fold-top"><span class="nc-fold-name" :title="nameOf(r)">{{ nameOf(r) }}</span><span class="nc-cnt">{{ t("{n} 条", { n: r.count }) }}</span></div>
                <div class="nc-fold-sub" :title="line(r)">{{ line(r) }}</div>
              </div>
              <Btn variant="out" size="xs" @click="nc.view(r.path, r.revision)">{{ t("查看") }}</Btn>
              <Btn variant="primary" size="xs" @click="nc.update(r)">{{ t("更新") }}</Btn>
            </div>
          </div>
          <div class="nc-fold-foot">
            <span>{{ t("共 {copies} 个工作副本，{n} 个新提交", { copies: nc.items.length, n: total(nc.items) }) }}</span>
            <Btn variant="link" size="xs" @click="nc.clear()">{{ t("全部忽略") }}</Btn>
          </div>
        </template>
      </div>
    </TransitionGroup>
  </div>
</template>
