<script setup lang="ts">
import { t } from "../../i18n";
import { computed } from "vue";
import { useAccessStore } from "../../stores/access";
import { segments } from "../../utils/access";
import { hideIssueTip, showIssueTip } from "./issueTip";

/**
 * 一段提交说明：问题单号变成链接（规则来自仓库属性或这台电脑上的设置），搜索命中的字用黄色底。
 * 没有规则时就是普通文字。点链接用系统浏览器打开，悬停 0.35 秒出地址提示。
 */
const props = defineProps<{ text: string; path: string | null | undefined; query?: string }>();
const access = useAccessStore();
const segs = computed(() => segments(props.text, access.matchesOf(props.path, props.text), props.query ?? ""));
function open(e: MouseEvent, link: { text: string; url: string }) {
  e.preventDefault();
  e.stopPropagation();
  hideIssueTip();
  access.openIssue(link);
}
</script>

<template>
  <template v-for="(s, i) in segs" :key="i">
    <a v-if="s.link" class="iss" :href="s.link.url" rel="noopener" @click="open($event, s.link!)" @mouseenter="showIssueTip($event.currentTarget as HTMLElement, () => t('在浏览器里打开 {text}', { text: s.link!.text }), s.link!.url)" @mouseleave="hideIssueTip"><mark v-if="s.hit">{{ s.text }}</mark><template v-else>{{ s.text }}</template></a>
    <mark v-else-if="s.hit">{{ s.text }}</mark>
    <template v-else>{{ s.text }}</template>
  </template>
</template>
