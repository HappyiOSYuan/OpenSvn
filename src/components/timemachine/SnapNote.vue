<script setup lang="ts">
import { Archive, CircleAlert, FileWarning, Info } from "lucide-vue-next";
import { computed } from "vue";

/** 说明条：info 蓝（快照说明）、warn 琥珀（超过 50 MB 不存快照）、red 红（快照没存好）、plain 中性。 */
const props = withDefaults(defineProps<{ kind?: "info" | "warn" | "red" | "plain"; icon?: "archive" | "info" }>(), { kind: "info", icon: "archive" });
const Icon = computed(() => (props.kind === "warn" ? FileWarning : props.kind === "red" ? CircleAlert : props.icon === "info" || props.kind === "plain" ? Info : Archive));
</script>

<template>
  <div :class="['note', 'tm-note', props.kind === 'plain' ? '' : props.kind]" :role="kind === 'red' ? 'alert' : undefined">
    <component :is="Icon" class="ic" aria-hidden="true" />
    <span><slot /></span>
  </div>
</template>
