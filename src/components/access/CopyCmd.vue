<script setup lang="ts">
import CopyBtn from "../server/CopyBtn.vue";

/** 可复制的命令：等宽字体的命令 + 右侧复制按钮（点后换成对勾）。 */
defineProps<{ text: string; title?: string }>();
</script>

<template>
  <div class="ah-cmd"><code class="selectable">{{ text }}</code><CopyBtn :text="text" :title="title ?? '复制命令'" /></div>
</template>
