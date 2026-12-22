<script setup lang="ts">
import { T } from "../../../i18n/T";
import { t } from "../../../i18n";
import { EyeOff, FolderTree } from "lucide-vue-next";
import { ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; path: string }>();
const files = useFilesStore();
const busy = ref(false);
async function submit() {
  busy.value = true;
  const p = props.path;
  files.closeDialog();
  await files.doExclude(props.wc, p);
}
</script>

<template>
  <Dialog :open="true" :title="t('从工作副本中排除 {name}', { name: nameOf(path) })" :icon="EyeOff" :width="484" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("把这个目录从本地删掉，服务器上不变。以后更新也不会再取回它，需要时随时可以取回。") }}</p>
    <div class="fcard-list">
      <div class="fcard">
        <FolderTree class="ficon" />
        <div style="min-width: 0"><div class="nm2 trunc">{{ nameOf(path) }}</div><div class="p2 trunc">{{ parentOf(path) || t('工作副本根目录') }}</div></div>
      </div>
    </div>
    <div class="note"><span><T k="命令是 {cmd}。排除后它在「全部文件」里显示成灰色，右键或点「取回」就能拿回来。目录里有没提交的改动时，svn 会拒绝，先提交或还原它们。"><template #cmd><span class="mono">svn update --set-depth exclude</span></template></T></span></div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" @click="submit"><EyeOff class="ic sm" />{{ t("排除") }}</Btn>
    </template>
  </Dialog>
</template>
