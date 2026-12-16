<script setup lang="ts">
import { RefreshCw } from "lucide-vue-next";
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    variant?: "default" | "primary" | "ghost" | "danger";
    size?: "md" | "lg" | "xs";
    icon?: boolean;
    loading?: boolean;
    disabled?: boolean;
    /** Faded-out disabled look (opacity) used while a page is loading or busy. */
    dim?: boolean;
    type?: "button" | "submit";
  }>(),
  { variant: "default", size: "md", type: "button" },
);

const classes = computed(() => [
  "btn",
  props.variant !== "default" && props.variant,
  props.size !== "md" && props.size,
  { icon: props.icon, loading: props.loading, disabled: props.disabled && !props.dim, dis: props.dim && props.disabled },
]);
</script>

<template>
  <button :class="classes" :type="type" :disabled="disabled || loading" :aria-busy="loading || undefined">
    <RefreshCw v-if="loading" class="ic sm spin" aria-hidden="true" />
    <slot />
  </button>
</template>
