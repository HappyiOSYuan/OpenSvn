<script setup lang="ts">
import { Lock } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { kindOf, nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; targets: string[] }>();
const files = useFilesStore();
const comment = ref("");
const busy = ref(false);

const items = computed(() => props.targets.map((t) => ({ path: t, item: files.findItem(props.wc, t) })));
const title = computed(() => (props.targets.length === 1 ? `给 ${nameOf(props.targets[0])} 加锁` : `给 ${props.targets.length} 个文件加锁`));
async function submit() {
  if (busy.value) return;
  busy.value = true;
  const targets = [...props.targets];
  files.closeDialog();
  await files.doLock(props.wc, targets, comment.value.trim());
}
</script>

<template>
  <Dialog :open="true" :title="title" :icon="Lock" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">加锁后别人不能提交{{ targets.length === 1 ? "这个文件" : "这些文件" }}，直到你提交或解锁。锁记在服务器上（svn lock），需要连接服务器。</p>
    <div class="fcard-list">
      <div v-for="x in items" :key="x.path" class="fcard">
        <component :is="x.item ? kindOf(x.item)[1] : kindOf({ kind: 'file', name: x.path, status: 'normal', external: false })[1]" class="ficon" />
        <div style="min-width: 0">
          <div class="nm2 trunc">{{ nameOf(x.path) }}</div>
          <div class="p2 trunc">{{ parentOf(x.path) || "工作副本根目录" }}</div>
        </div>
        <span v-if="x.item?.needs_lock" class="tag mod sm r">加锁后变为可写</span>
      </div>
    </div>
    <div>
      <div class="fl-l">锁说明<span class="muted">可选，别人查锁时会看到</span></div>
      <textarea v-model="comment" class="tx ui" data-autofocus placeholder="例如：改发票抬头字段，下午提交" aria-label="锁说明" @keydown.meta.enter="submit" @keydown.ctrl.enter="submit" />
    </div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">取消</Btn>
      <Btn variant="primary" :loading="busy" @click="submit"><Lock class="ic sm" />加锁</Btn>
    </template>
  </Dialog>
</template>
