<script setup lang="ts">
import { Pencil } from "lucide-vue-next";
import { nextTick, ref, watch } from "vue";
import { toCommandError } from "../../api/svn";
import Btn from "../ui/Btn.vue";
import { t } from "../../i18n";

/** A one-line note edited in place: Enter saves, Esc gives up, an empty text removes it. */
const props = defineProps<{ text: string; placeholder: string; label: string; save: (text: string) => Promise<unknown>; stacked?: boolean }>();
const MAX = 100;
const editing = ref(false);
const draft = ref("");
const busy = ref(false);
const error = ref("");
const input = ref<HTMLInputElement | null>(null);
const opener = ref<HTMLButtonElement | null>(null);

async function start() {
  draft.value = props.text;
  error.value = "";
  editing.value = true;
  await nextTick();
  input.value?.focus();
}
async function stop() {
  editing.value = false;
  await nextTick();
  opener.value?.focus();
}
async function commit() {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await props.save(draft.value.trim());
    await stop();
  } catch (e) {
    error.value = toCommandError(e).message;
  } finally {
    busy.value = false;
  }
}
// The same component shows another account or repository: drop what was being typed.
watch(() => props.label, () => (editing.value = false));
function onKey(e: KeyboardEvent) {
  // Enter while an input method is composing picks the candidate, it does not save.
  if (e.isComposing) return;
  if (e.key === "Enter") {
    e.preventDefault();
    void commit();
  } else if (e.key === "Escape") {
    e.stopPropagation();
    void stop();
  }
}
</script>

<template>
  <div v-if="editing" :class="['note-edit', { stacked }]">
    <input ref="input" v-model="draft" class="input" :maxlength="MAX" :placeholder="placeholder" :aria-label="label" @keydown="onKey" />
    <div class="note-edit-acts">
      <span class="note-count">{{ draft.length }}/{{ MAX }}</span>
      <span class="sp" />
      <Btn variant="primary" size="xs" :loading="busy" @click="commit">{{ t("保存") }}</Btn>
      <Btn variant="ghost" size="xs" @click="stop">{{ t("取消") }}</Btn>
    </div>
    <span v-if="error" class="sv-fe">{{ error }}</span>
  </div>
  <button v-else ref="opener" type="button" :class="['note-inline-btn', { empty: !text }]" :title="t('编辑{label}', { label })" :aria-label="t('编辑{label}', { label })" @click="start">
    <Pencil class="ic" />
    <span>{{ text || placeholder }}</span>
  </button>
</template>
