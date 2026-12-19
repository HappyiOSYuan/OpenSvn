<script setup lang="ts">
import { CircleAlert, RefreshCw } from "lucide-vue-next";
import type { CommandError } from "../../api/types";
import Btn from "../ui/Btn.vue";
import PrecommitModal from "./PrecommitModal.vue";

defineProps<{
  open: boolean;
  error: CommandError | null;
  fileCount: number;
  branch: string;
  narrow: boolean;
}>();
const emit = defineEmits<{ cancel: []; skip: []; retry: [] }>();
</script>

<template>
  <PrecommitModal :open="open" title="提交前检查未能完成" sub="读取文件差异时 svn 返回错误，本次未执行规则检查" tone="err" :width="540" :narrow="narrow" closable @close="emit('cancel')">
    <template #icon><CircleAlert class="ic md tint-red" /></template>
    <p class="pk-desc-p">OpenSvn 无法读取所选文件的改动内容，本次未检查调试代码、疑似密钥、大文件与同目录未加入文件。若选择跳过检查，将直接把 {{ fileCount }} 个文件提交到 {{ branch }}。</p>
    <pre class="pk-errcode selectable">{{ error?.message }}</pre>
    <template #footer>
      <Btn @click="emit('cancel')">取消</Btn>
      <div class="pk-acts">
        <Btn class="warn-outline" @click="emit('skip')">跳过检查直接提交</Btn>
        <Btn variant="primary" data-autofocus @click="emit('retry')"><RefreshCw class="ic sm inv" />重试</Btn>
      </div>
    </template>
  </PrecommitModal>
</template>
