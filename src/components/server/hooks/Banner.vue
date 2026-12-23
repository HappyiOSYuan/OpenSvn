<script setup lang="ts">
import { CircleAlert, Info, TriangleAlert } from "lucide-vue-next";
import { computed, type Component } from "vue";

/** A notice of a hook page: fixing is the filled button, switching off an outlined one. */
const props = defineProps<{ tone?: "err" | "warn" | "info"; title?: string; icon?: Component }>();
const ic = computed(() => props.icon ?? (props.tone === "err" ? CircleAlert : props.tone === "warn" ? TriangleAlert : Info));
</script>

<template>
  <div :class="['hk-ban', tone && `is-${tone}`]" :role="tone === 'err' || tone === 'warn' ? 'alert' : undefined">
    <component :is="ic" class="hk-ban-ic" aria-hidden="true" />
    <div class="hk-ban-b">
      <b v-if="title">{{ title }}</b>
      <div><slot /></div>
    </div>
    <div v-if="$slots.acts" class="hk-ban-a"><slot name="acts" /></div>
  </div>
</template>
