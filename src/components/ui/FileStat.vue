<script setup lang="ts">
defineProps<{ stat?: { added: number; removed: number } | null }>();
</script>

<template>
  <span v-if="stat && (stat.added || stat.removed)" class="stat">
    <span v-if="stat.added" class="plus">+{{ stat.added }}</span><span v-if="stat.removed" class="minus">−{{ stat.removed }}</span>
  </span>
</template>
