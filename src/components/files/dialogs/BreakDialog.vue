<script setup lang="ts">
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
const owner = computed(() => props.info.server?.owner ?? "别人");
async function submit() {
  busy.value = true;
  const p = props.path;
  files.closeDialog();
  await files.doUnlock(props.wc, [p], true);
}
</script>

<template>
  <Dialog :open="true" :title="`强制解除 ${owner} 的锁？`" :icon="LockOpen" danger @close="files.closeDialog()">
    <div class="fcard">
      <LockOpen class="ficon" />
      <div style="min-width: 0">
        <div class="nm2 trunc">{{ nameOf(path) }}</div>
        <div class="p2 trunc">{{ owner }} 锁定于 {{ fmtWhen(info.server?.created) }}{{ info.server?.comment ? `：「${info.server.comment}」` : "" }}</div>
      </div>
    </div>
    <div class="impact"><b>强制解锁后：</b>{{ owner }} 的锁立即失效，对方提交这个文件时会失败，需要重新加锁。如果对方正在改，你们的改动可能互相覆盖。</div>
    <div class="note warn"><span>请先和 {{ owner }} 确认。服务器可能不允许强制解锁（取决于仓库的钩子设置）。</span></div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="files.closeDialog()">取消</Btn>
      <Btn variant="red" :loading="busy" @click="submit">强制解锁</Btn>
    </template>
  </Dialog>
</template>
