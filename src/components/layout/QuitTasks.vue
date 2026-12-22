<script setup lang="ts">
// The app refuses to close while an export, an import or a test run would be cancelled by it, and
// asks first. The main process knows which are running (also after a reload of the page).
import { Power } from "lucide-vue-next";
import { onBeforeUnmount, onMounted, ref } from "vue";
import { useBulkUsersStore } from "../../stores/bulkUsers";
import { useHooksStore } from "../../stores/hooks";
import { quitCancel, quitText, quitTitle, quitWait, type QuitTask } from "../../utils/quitTasks";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";

const hooks = useHooksStore();
const bulk = useBulkUsersStore();
const tasks = ref<QuitTask[] | null>(null);
/** The user chose to quit: the close asked for again goes through. */
let accepted = false;

function guard(ev: BeforeUnloadEvent) {
  if (accepted) {
    accepted = false;
    return;
  }
  // An unsaved hook script and passwords nobody kept are asked about first; the close is then asked
  // for again. While accounts are being written the window just stays.
  if (hooks.dirty || bulk.unkept || (bulk.open && bulk.step === 3)) return;
  const running = window.opensvn?.closeTasks?.() ?? [];
  if (!running.length) return;
  ev.preventDefault();
  ev.returnValue = false;
  tasks.value = running;
}
onMounted(() => window.addEventListener("beforeunload", guard));
onBeforeUnmount(() => window.removeEventListener("beforeunload", guard));

function answer(proceed: boolean) {
  tasks.value = null;
  accepted = proceed;
  window.opensvn?.closeAnswer?.(proceed);
}
</script>

<template>
  <Dialog :open="!!tasks" :title="quitTitle()" :width="480" :icon="Power" @close="answer(false)">
    <p v-if="tasks" style="margin: 0; overflow-wrap: anywhere">{{ quitText(tasks) }}</p>
    <template #footer>
      <Btn variant="out" data-autofocus @click="answer(false)">{{ quitWait() }}</Btn>
      <Btn variant="red" @click="answer(true)">{{ quitCancel() }}</Btn>
    </template>
  </Dialog>
</template>
