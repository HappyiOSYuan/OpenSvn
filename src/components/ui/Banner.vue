<script setup lang="ts">
defineProps<{ kind: "info" | "ok" | "warn" | "err" }>();
</script>

<template>
  <Transition name="banner" appear>
    <div :class="['banner', kind]" role="status"><slot /></div>
  </Transition>
</template>
