<script setup lang="ts">
defineProps<{ w?: string | number; h?: string | number; shape?: "line" | "sq" | "pill" | "input" }>();
const px = (v?: string | number) => (typeof v === "number" ? `${v}px` : v);
</script>

<template>
  <span :class="['sk', shape && shape !== 'line' && (shape === 'sq' ? 'sq' : shape)]" :style="{ width: px(w), height: px(h) }" aria-hidden="true" />
</template>
