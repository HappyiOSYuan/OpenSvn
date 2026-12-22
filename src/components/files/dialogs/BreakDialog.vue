<script setup lang="ts">
import { t } from "../../../i18n";
import { LockOpen } from "lucide-vue-next";
import { computed, ref } from "vue";
import type { LockInfo } from "../../../api/types";
import { useFilesStore } from "../../../stores/files";
import { fmtWhen, nameOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; path: string; info: LockInfo }>();
const files = useFilesStore();
const busy = ref(false);
const owner = computed(() => props.info.server?.owner ?? t("别人"));
async function submit() {
  busy.value = true;
  const p = props.path;
  files.closeDialog();
  await files.doUnlock(props.wc, [p], true);
}
</script>

<template>
  <Dialog :open="true" :title="t('强制解除 {owner} 的锁？', { owner })" :icon="LockOpen" danger @close="files.closeDialog()">
    <div class="fcard">
      <LockOpen class="ficon" />
      <div style="min-width: 0">
        <div class="nm2 trunc">{{ nameOf(path) }}</div>
        <div class="p2 trunc">{{ info.server?.comment ? t("{owner} 锁定于 {time}：「{comment}」", { owner, time: fmtWhen(info.server?.created), comment: info.server.comment }) : t("{owner} 锁定于 {time}", { owner, time: fmtWhen(info.server?.created) }) }}</div>
      </div>
    </div>
    <div class="impact"><b>{{ t("强制解锁后：") }}</b>{{ t("{owner} 的锁立即失效，对方提交这个文件时会失败，需要重新加锁。如果对方正在改，你们的改动可能互相覆盖。", { owner }) }}</div>
    <div class="note warn"><span>{{ t("请先和 {owner} 确认。服务器可能不允许强制解锁（取决于仓库的钩子设置）。", { owner }) }}</span></div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="red" :loading="busy" @click="submit">{{ t("强制解锁") }}</Btn>
    </template>
  </Dialog>
</template>
