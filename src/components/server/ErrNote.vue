<script setup lang="ts">
import { CircleAlert } from "lucide-vue-next";
import CopyBtn from "./CopyBtn.vue";
import "../../styles/dump.css";

/** A failure with the server's own words: shown in full, selectable, copyable. */
defineProps<{ title: string; text: string }>();
</script>

<template>
  <div class="note red ds-note" role="alert">
    <CircleAlert class="ic" />
    <span><b>{{ title }}</b><div class="ds-text">{{ text }}</div></span>
    <CopyBtn :text="text" title="复制错误原文" />
  </div>
</template>
