<script setup lang="ts">
import { CircleAlert } from "lucide-vue-next";

defineProps<{ title: string; desc?: string; detail?: string }>();
</script>

<template>
  <div class="state-box">
    <div class="state-ic err"><CircleAlert class="ic tint-red lg" /></div>
    <h3 class="state-title">{{ title }}</h3>
    <p v-if="desc" class="state-desc">{{ desc }}</p>
    <pre v-if="detail" class="state-code selectable">{{ detail }}</pre>
    <div v-if="$slots.default" class="state-acts"><slot /></div>
  </div>
</template>
