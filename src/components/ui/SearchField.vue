<script setup lang="ts">
import { Search, X } from "lucide-vue-next";

defineProps<{ modelValue: string; placeholder?: string; wide?: boolean; filledStyle?: boolean }>();
defineEmits<{ "update:modelValue": [value: string] }>();
</script>

<template>
  <label :class="['search', { w: wide, filled: filledStyle && modelValue }]">
    <Search class="ic sm" aria-hidden="true" />
    <input
      type="text"
      :value="modelValue"
      :placeholder="placeholder"
      @input="$emit('update:modelValue', ($event.target as HTMLInputElement).value)"
    />
    <button v-if="modelValue" type="button" class="input-btn" aria-label="清除" @click="$emit('update:modelValue', '')">
      <X class="ic xs" />
    </button>
  </label>
</template>
