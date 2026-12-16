<script setup lang="ts">
defineProps<{ active?: boolean; tone?: "conflict"; count?: number | string }>();
</script>

<template>
  <button type="button" :class="['chip', { on: active }, tone && `c-${tone}`]" :aria-pressed="active">
    <slot /><b v-if="count !== undefined">{{ count }}</b>
  </button>
</template>
