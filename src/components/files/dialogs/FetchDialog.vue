<script setup lang="ts">
import { FolderDown } from "lucide-vue-next";
import { ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { nameOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";
import "../../../styles/repo.css";

const props = defineProps<{ wc: string; path: string }>();
const files = useFilesStore();
const depth = ref<"infinity" | "files" | "immediates">("infinity");
const DEPTHS = [
  { v: "infinity" as const, l: "全部", s: "目录和里面所有的内容" },
  { v: "files" as const, l: "只有这一层的文件", s: "不取子目录" },
  { v: "immediates" as const, l: "只有直接子目录", s: "这一层的文件和子目录，子目录先是空的" },
];
async function submit() {
  const p = props.path;
  const d = depth.value;
  files.closeDialog();
  await files.doFetch(props.wc, p, d);
}
</script>

<template>
  <Dialog :open="true" :title="`取回 ${nameOf(path)}`" :icon="FolderDown" :width="484" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">从服务器把这个目录取回工作副本。选取回多深。</p>
    <div class="dep" role="radiogroup" aria-label="取回深度">
      <div v-for="d in DEPTHS" :key="d.v" :class="['o', { on: depth === d.v }]" role="radio" :aria-checked="depth === d.v" tabindex="0" @click="depth = d.v" @keydown.enter.prevent="depth = d.v" @keydown.space.prevent="depth = d.v">
        <span class="rd" /><span class="l">{{ d.l }}</span><span class="f">{{ d.v === "infinity" ? "" : `--depth ${d.v}` }}</span><span class="s">{{ d.s }}</span>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">取消</Btn>
      <Btn variant="primary" data-autofocus @click="submit">取回</Btn>
    </template>
  </Dialog>
</template>
