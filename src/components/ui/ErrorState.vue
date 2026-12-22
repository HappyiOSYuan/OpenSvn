<script setup lang="ts">
import LogLink from "./LogLink.vue";
import { CircleAlert } from "lucide-vue-next";
import { t } from "../../i18n";

/** 读取失败类的错误卡（handoff 3.12）：左对齐 520 宽，红 / 琥珀图标块 + 标题 + 说明 + 等宽原文框 + 按钮。 */
defineProps<{ title: string; desc?: string; detail?: string; tone?: "err" | "warn"; detailLabel?: string }>();
</script>

<template>
  <div class="state-box err-card">
    <div class="err-card-in">
      <div :class="['state-ic', tone ?? 'err']"><slot name="icon"><CircleAlert /></slot></div>
      <h3 class="state-title">{{ title }}</h3>
      <p v-if="desc" class="state-desc">{{ desc }}</p>
      <template v-if="detail">
        <div class="raw-l">{{ detailLabel ?? t("错误原文") }}<LogLink /></div>
        <pre class="state-code selectable">{{ detail }}</pre>
      </template>
      <div v-if="$slots.default" class="state-acts"><slot /></div>
    </div>
  </div>
</template>
