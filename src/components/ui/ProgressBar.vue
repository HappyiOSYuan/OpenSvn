<script setup lang="ts">
/** 3px thin bar: flowing when `value` is missing, determinate (0-100) otherwise. */
defineProps<{ value?: number | null }>();
</script>

<template>
  <div class="pbar" role="progressbar" :aria-valuenow="value ?? undefined">
    <div v-if="value == null" class="pbar-fill" />
    <div v-else class="pbar-fill det" :style="{ width: Math.min(100, value) + '%' }" />
  </div>
</template>
