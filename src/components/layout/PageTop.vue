<script setup lang="ts">
defineProps<{ title: string; sub?: string }>();
</script>

<template>
  <div class="top">
    <div class="top-l">
      <span class="top-title">{{ title }}</span>
      <span v-if="sub" class="top-sub mono trunc">{{ sub }}</span>
      <slot name="after" />
    </div>
    <div v-if="$slots.default" class="top-r"><slot /></div>
  </div>
</template>
