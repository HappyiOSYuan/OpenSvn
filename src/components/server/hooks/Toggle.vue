<script setup lang="ts">
import { Check } from "lucide-vue-next";

/** The hooks' switch: position and a glyph tell the state, never the color alone. */
defineProps<{ on: boolean; label: string; disabled?: boolean; title?: string; kind?: "empty" | "error" | "draft" }>();
const emit = defineEmits<{ toggle: [] }>();
const GLYPH = { empty: "○", error: "!", draft: "◦" };
</script>

<template>
  <button type="button" :class="['hk-sw', kind ? `is-${kind}` : on ? 'is-on' : '']" role="switch" :aria-checked="on" :aria-label="label" :title="title ?? label" :disabled="disabled" @click.stop="emit('toggle')" @keydown.enter.stop @keydown.space.stop>
    <span class="hk-sw-g" aria-hidden="true"><Check v-if="on && !kind" /><template v-else>{{ kind ? GLYPH[kind] : "−" }}</template></span>
    <i aria-hidden="true" />
  </button>
</template>
