<script setup lang="ts">
import { Trash2 } from "lucide-vue-next";
import { computed, ref } from "vue";
import type { ForceItem } from "../../../api/types";
import { useFilesStore } from "../../../stores/files";
import { useWcStore } from "../../../stores/wc";
import { trashName } from "../../../utils/conflict";
import { isUnversioned, kindOf, nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; targets: string[] }>();
const files = useFilesStore();
const wcs = useWcStore();
const busy = ref(false);
const extra = ref<ForceItem[] | null>(null);

const items = computed(() => props.targets.map((t) => ({ path: t, item: files.findItem(props.wc, t) })));
const untracked = computed(() => items.value.filter((x) => x.item && isUnversioned(x.item)).map((x) => x.path));
const versioned = computed(() => props.targets.filter((t) => !untracked.value.includes(t)));
const onlyUntracked = computed(() => versioned.value.length === 0);
const single = computed(() => props.targets.length === 1);
const title = computed(() => (single.value ? `删除 ${nameOf(props.targets[0])}` : `删除 ${props.targets.length} 项`));

/** What would be lost: from the status list, plus whatever svn reported when it refused. */
const impact = computed<ForceItem[]>(() => {
  const list = extra.value ?? files.deleteImpact(wcs.snap(props.wc)?.items ?? [], versioned.value);
  return list;
});
const changedLoss = computed(() => impact.value.filter((i) => i.status !== "unversioned"));
const untrackedLoss = computed(() => impact.value.filter((i) => i.status === "unversioned"));
const isDir = computed(() => items.value.some((x) => x.item?.kind === "dir"));

async function submit() {
  busy.value = true;
  const force = impact.value.length > 0;
  const r = await files.deleteItems(props.wc, versioned.value, untracked.value, force);
  if (r.ok) files.closeDialog();
  else {
    busy.value = false;
    if (r.need) extra.value = r.need;
  }
}
const short = (l: ForceItem[]) => l.slice(0, 3).map((i) => nameOf(i.path)).join("、") + (l.length > 3 ? ` 等 ${l.length} 项` : "");
</script>

<template>
  <Dialog :open="true" :title="title" :icon="Trash2" danger @close="files.closeDialog()">
    <p v-if="onlyUntracked" class="dlg-desc" style="margin: 0">还没有加入版本控制，删除后会移到{{ trashName() }}，可以从{{ trashName() }}找回。</p>
    <p v-else class="dlg-desc" style="margin: 0">用 svn delete 记为删除：{{ isDir ? "目录" : single ? "文件" : "它们" }}从磁盘上移除，提交后从仓库删除，历史保留。提交前可以还原。</p>
    <div class="fcard-list">
      <div v-for="x in items" :key="x.path" class="fcard">
        <component :is="x.item ? (x.item.kind === 'dir' ? kindOf(x.item)[1] : kindOf(x.item)[1]) : kindOf({ kind: 'file', name: x.path, status: 'normal', external: false })[1]" class="ficon" />
        <div style="min-width: 0"><div class="nm2 trunc">{{ nameOf(x.path) }}</div><div class="p2 trunc">{{ parentOf(x.path) || "工作副本根目录" }}</div></div>
      </div>
    </div>
    <div v-if="changedLoss.length" class="impact">
      <b>{{ changedLoss.length === 1 && !isDir ? "这个文件有本地改动，删除后改动会一起丢掉。" : `里面有 ${changedLoss.length} 个文件有本地改动，删除后这些改动会一起丢掉。` }}</b>
      <ul v-if="isDir || changedLoss.length > 1"><li v-for="i in changedLoss.slice(0, 20)" :key="i.path">{{ i.path }}</li></ul>
    </div>
    <div v-if="untrackedLoss.length" class="impact warn">
      目录里有 {{ untrackedLoss.length }} 个未跟踪的项（{{ short(untrackedLoss) }}）。svn 不管理它们，会一起从磁盘移除。
    </div>
    <div class="note"><span>{{ onlyUntracked ? "删除前会把文件存为快照，" : "删除前会把有改动和未跟踪的文件存为快照，" }}之后可以在工作区顶栏「时光机」里恢复。</span></div>
    <template #footer>
      <Btn variant="out" data-autofocus @click="files.closeDialog()">取消</Btn>
      <Btn variant="red" :loading="busy" @click="submit">{{ onlyUntracked ? `移到${trashName()}` : extra ? "仍要删除" : "删除" }}</Btn>
    </template>
  </Dialog>
</template>
