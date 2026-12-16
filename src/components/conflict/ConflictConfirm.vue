<script setup lang="ts">
import { TriangleAlert } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { middleEllipsis } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import StatusBadge from "../ui/StatusBadge.vue";

const props = defineProps<{
  open: boolean;
  title: string;
  desc: string;
  confirmLabel: string;
  busy?: boolean;
  /** The file the dialog is about (name, directory, and an optional stat line such as "+18 −4"). */
  name?: string;
  dir?: string;
  stat?: { added: number; removed: number } | null;
  lossTitle?: string;
  loss?: string[];
  tip?: string;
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
        <div ref="modal" class="modal confirm cf-modal" role="alertdialog" aria-modal="true" :aria-label="title" tabindex="-1">
          <div class="modal-h confirm-h">
            <div class="modal-h-ic"><TriangleAlert class="ic md tint-red" /></div>
            <div class="modal-title">{{ title }}</div>
          </div>
          <div class="modal-b confirm-b">
            <p class="modal-desc">{{ desc }}</p>
            <div v-if="name" class="modal-file">
              <StatusBadge kind="conflict" />
              <div class="modal-file-info">
                <span class="modal-file-name trunc">{{ name }}</span>
                <span v-if="dir" class="modal-file-dir mono trunc" :title="dir">{{ middleEllipsis(dir, 54) }}</span>
              </div>
              <span v-if="stat" class="stat"><span class="plus">+{{ stat.added }}</span><span class="minus">−{{ stat.removed }}</span></span>
            </div>
            <div v-if="loss?.length" class="modal-loss">
              <div class="modal-loss-title">{{ lossTitle }}</div>
              <ul>
                <li v-for="l in loss" :key="l">{{ l }}</li>
              </ul>
            </div>
            <div v-if="tip" class="modal-tip">{{ tip }}</div>
          </div>
          <div class="modal-f">
            <Btn :disabled="busy" @click="emit('close')">取消</Btn>
            <Btn variant="danger" :loading="busy" @click="emit('confirm')"><TriangleAlert v-if="!busy" class="ic sm inv" />{{ confirmLabel }}</Btn>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
