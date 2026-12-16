<script setup lang="ts">
import { Check } from "lucide-vue-next";

defineProps<{ modelValue: boolean; indeterminate?: boolean; disabled?: boolean; label?: string }>();
defineEmits<{ "update:modelValue": [value: boolean] }>();
</script>

<template>
  <button
    type="button"
    class="check-row"
    role="checkbox"
    :aria-checked="indeterminate ? 'mixed' : modelValue"
    :disabled="disabled"
    @click="$emit('update:modelValue', !modelValue)"
  >
    <span :class="['cb', { on: modelValue && !indeterminate, half: indeterminate, dis: disabled }]">
      <Check v-if="modelValue && !indeterminate" class="ic inv xs" />
    </span>
    <span v-if="label || $slots.default"><slot>{{ label }}</slot></span>
  </button>
</template>
