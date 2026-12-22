<script setup lang="ts">
defineProps<{ on: boolean; label: string; disabled?: boolean; title?: string }>();
const emit = defineEmits<{ toggle: [] }>();
</script>

<template>
  <button type="button" :class="['ah-sw', { on }]" role="switch" :aria-checked="on" :aria-label="label" :title="title ?? label" :disabled="disabled" @click.stop="emit('toggle')" @keydown.enter.stop @keydown.space.stop><i /></button>
</template>
