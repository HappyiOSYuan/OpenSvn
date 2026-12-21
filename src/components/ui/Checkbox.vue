<script setup lang="ts">
import { Check } from "lucide-vue-next";

defineProps<{ indeterminate?: boolean; disabled?: boolean; label?: string }>();
const model = defineModel<boolean>({ required: true });
</script>

<template>
  <button
    type="button"
    class="check-row"
    role="checkbox"
    :aria-checked="indeterminate ? 'mixed' : model"
    :disabled="disabled"
    @click="model = !model"
  >
    <span :class="['cb', { on: model && !indeterminate, half: indeterminate, dis: disabled }]">
      <Check v-if="model && !indeterminate" class="ic inv xs" />
    </span>
    <span v-if="label || $slots.default"><slot>{{ label }}</slot></span>
  </button>
</template>
