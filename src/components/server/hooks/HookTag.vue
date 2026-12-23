<script setup lang="ts">
import { Bell, CircleAlert, FileCode, Info, ShieldCheck } from "lucide-vue-next";

/** What a hook is doing; `icon` adds the glyph of the tone (pane headers). */
defineProps<{ tone: string; text: string; icon?: boolean }>();
const ICONS: Record<string, unknown> = { ok: ShieldCheck, info: Bell, err: CircleAlert, warn: FileCode, hollow: Info };
</script>

<template>
  <span :class="['hk-tag', `is-${tone}`]"><component :is="ICONS[tone]" v-if="icon && ICONS[tone]" aria-hidden="true" />{{ text }}</span>
</template>
