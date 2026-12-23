<script setup lang="ts">
import { CircleAlert, ScrollText } from "lucide-vue-next";
import { ref, watch } from "vue";
import * as api from "../../../api/server";
import type { HookLog, HookName } from "../../../api/types";
import { useServerStore } from "../../../stores/server";
import { hookTitle } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";
import { t } from "../../../i18n";

/** The records a post hook keeps, newest first. */
const props = defineProps<{ hook: HookName | null }>();
const emit = defineEmits<{ close: [] }>();
const sv = useServerStore();
const LIMIT = 200;
const log = ref<HookLog | null>(null);
const error = ref("");
const title = ref("");
let seq = 0;
watch(
  () => props.hook,
  async (hook) => {
    if (!hook) return;
    const my = ++seq;
    title.value = t("{title}的记录", { title: hookTitle(hook) });
    log.value = null;
    error.value = "";
    try {
      const r = await api.hookLogRead(sv.nodeId, sv.curRepo ?? "", hook, LIMIT);
      if (my === seq) log.value = r;
    } catch (e) {
      if (my === seq) error.value = sv.noteErr(e);
    }
  },
);
</script>

<template>
  <Dialog :open="!!hook" :title="title" :width="600" :icon="ScrollText" @close="emit('close')">
    <div v-if="error" class="note red"><CircleAlert class="ic" /><span>{{ error }}</span></div>
    <p v-else-if="!log" class="dlg-desc">{{ t("正在读取记录") }}</p>
    <template v-else>
      <p class="dlg-desc">{{ t("新的在上面。记录文件：") }}<span class="mono hk-path">{{ log.path }}</span></p>
      <p v-if="!log.lines.length" class="dlg-desc hk-log-none">{{ t("还没有记录。开启记录并应用后，发生过的操作会出现在这里。") }}</p>
      <pre v-else class="hk-log selectable" tabindex="0">{{ log.lines.join("\n") }}</pre>
      <p v-if="log.truncated" class="dlg-desc">{{ t("只显示最近 {n} 行，更早的在记录文件里。", { n: log.lines.length }) }}</p>
    </template>
    <template #footer><Btn variant="primary" @click="emit('close')">{{ t("完成") }}</Btn></template>
  </Dialog>
</template>
