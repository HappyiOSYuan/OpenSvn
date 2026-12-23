<script setup lang="ts">
import { t } from "../../i18n";
import { Info, TriangleAlert } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted } from "vue";
import { UNREACH_RE, useRelocateStore } from "../../stores/relocate";
import { useBranchStore } from "../../stores/branch";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import BranchMenu from "./BranchMenu.vue";
import MergePanel from "./MergePanel.vue";
import MergeUndoDialog from "./MergeUndoDialog.vue";
import NewBranchDialog from "./NewBranchDialog.vue";
import RejectDialog from "./RejectDialog.vue";

/** 分支、切换、合并的全局弹层，挂在 DialogHost 里；⌘B / Ctrl+B 打开分支菜单（应用菜单里没有占用）。 */
const br = useBranchStore();
const rl = useRelocateStore();
const unreach = computed(() => UNREACH_RE.test(br.fail.message));

function onKey(e: KeyboardEvent) {
  if (!(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== "b") return;
  if (!br.path) return;
  e.preventDefault();
  br.toggleMenuByKey();
}
onMounted(() => window.addEventListener("keydown", onKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));

function retry() {
  const f = br.fail.retry;
  br.fail.open = false;
  f?.();
}
</script>

<template>
  <BranchMenu />
  <NewBranchDialog />
  <MergePanel />
  <MergeUndoDialog />
  <RejectDialog />
  <Dialog :open="br.fail.open" :title="br.fail.title" :icon="TriangleAlert" danger :split="unreach" @close="br.fail.open = false">
    <p class="dlg-desc" style="margin: 0">{{ br.fail.desc || t("下面是 svn 的输出。") }}</p>
    <pre class="state-code selectable">{{ br.fail.message }}</pre>
    <div v-if="unreach" class="note info"><Info class="ic" /><span>{{ t('如果服务器换了地址（比如域名或端口变了），可以把工作副本改成新地址，不用重新检出。') }}</span></div>
    <template #footer>
      <Btn v-if="unreach" variant="ghost" @click="br.fail.open = false; rl.open()">{{ t('修改服务器地址…') }}</Btn>
      <Btn variant="out" @click="br.fail.open = false">{{ t('关闭') }}</Btn>
      <Btn v-if="br.fail.retry" variant="primary" @click="retry">{{ t('重试') }}</Btn>
    </template>
  </Dialog>
</template>
