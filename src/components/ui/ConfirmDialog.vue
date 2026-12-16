<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch, type Component } from "vue";
import Btn from "./Btn.vue";

const props = defineProps<{
  open: boolean;
  title: string;
  desc: string;
  icon: Component;
  confirmLabel: string;
  busy?: boolean;
}>();
const emit = defineEmits<{ confirm: []; close: [] }>();

const modal = ref<HTMLElement | null>(null);

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && !props.busy) {
    e.stopPropagation();
    emit("close");
  }
}
watch(
  () => props.open,
  async (o) => {
    if (o) {
      document.addEventListener("keydown", onKey, true);
      await nextTick();
      modal.value?.focus();
    } else document.removeEventListener("keydown", onKey, true);
  },
  { immediate: true },
);
onBeforeUnmount(() => document.removeEventListener("keydown", onKey, true));
</script>

<template>
  <Teleport to="body">
    <Transition name="dlg" appear>
      <div v-if="open" class="backdrop" @mousedown.self="!busy && emit('close')">
        <div ref="modal" class="modal confirm" role="alertdialog" aria-modal="true" :aria-label="title" tabindex="-1">
          <div class="modal-h confirm-h">
            <div class="modal-h-ic"><component :is="icon" class="ic md tint-red" /></div>
            <div class="modal-title">{{ title }}</div>
          </div>
          <div class="modal-b confirm-b">
            <p class="modal-desc">{{ desc }}</p>
            <div v-if="$slots.default" class="modal-files"><slot /></div>
          </div>
          <div class="modal-f">
            <Btn :disabled="busy" @click="emit('close')">取消</Btn>
            <Btn variant="danger" :loading="busy" @click="emit('confirm')"><component :is="icon" v-if="!busy" class="ic sm inv" />{{ confirmLabel }}</Btn>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
