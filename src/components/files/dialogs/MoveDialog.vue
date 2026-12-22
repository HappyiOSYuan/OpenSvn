<script setup lang="ts">
import { t } from "../../../i18n";
import { ChevronRight, Folder, FolderInput, LoaderCircle } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { nameOf, parentOf, sortItems } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; sources: string[]; dest?: string }>();
const files = useFilesStore();
const chosen = ref<string | null>(props.dest ?? null);
const open = ref<Record<string, true>>({});
const busy = ref(false);
const fs = computed(() => files.of(props.wc));

const here = computed(() => {
  const parents = [...new Set(props.sources.map(parentOf))];
  return parents.length === 1 ? parents[0] : null;
});
const title = computed(() => (props.sources.length === 1 ? t("移动 {name}", { name: nameOf(props.sources[0]) }) : t("移动 {n} 项", { n: props.sources.length })));

interface PRow {
  path: string;
  name: string;
  depth: number;
  state: "ok" | "here" | "self";
  loading: boolean;
  expandable: boolean;
  isOpen: boolean;
}
const rows = computed<PRow[]>(() => {
  const out: PRow[] = [];
  const stateOf = (p: string): PRow["state"] => {
    if (props.sources.some((s) => p === s || p.startsWith(`${s}/`))) return "self";
    if (p === here.value) return "here";
    return "ok";
  };
  out.push({ path: "", name: t("工作副本根目录"), depth: 0, state: stateOf(""), loading: false, expandable: false, isOpen: true });
  const walk = (dir: string, depth: number) => {
    const ds = fs.value.dirs[dir];
    if (!ds) return;
    for (const it of sortItems(ds.items, "name", "asc")) {
      if (it.kind !== "dir" || ["unversioned", "ignored", "missing", "deleted", "external"].includes(it.status)) continue;
      const isOpen = !!open.value[it.path];
      const sub = fs.value.dirs[it.path];
      out.push({ path: it.path, name: it.name, depth, state: stateOf(it.path), loading: isOpen && (!sub || sub.phase === "loading"), expandable: true, isOpen });
      if (isOpen) walk(it.path, depth + 1);
    }
  };
  walk("", 1);
  return out;
});

onMounted(async () => {
  await files.loadDir(props.wc, "");
  if (props.dest) {
    const parts = props.dest.split("/").filter(Boolean);
    let cur = "";
    for (const p of parts.slice(0, -1)) {
      cur = cur ? `${cur}/${p}` : p;
      open.value[cur] = true;
      await files.loadDir(props.wc, cur);
    }
  }
});
async function toggle(r: PRow) {
  if (r.isOpen) delete open.value[r.path];
  else {
    open.value[r.path] = true;
    await files.loadDir(props.wc, r.path);
  }
}
const target = computed(() => (chosen.value === null ? "" : chosen.value === "" ? t("（工作副本根目录）") : `${chosen.value}/`));
async function submit() {
  if (chosen.value === null) return;
  busy.value = true;
  const ok = await files.moveInto(props.wc, [...props.sources], chosen.value);
  if (ok) files.closeDialog();
  else busy.value = false;
}
</script>

<template>
  <Dialog :open="true" :title="title" :icon="FolderInput" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("用 svn move 移动，保留历史。提交时，原位置的删除和新位置的新增会一起提交。") }}</p>
    <div class="dpick" role="radiogroup" :aria-label="t('目标目录')">
      <div v-for="r in rows" :key="r.path || '/'" class="dp-wrap" :style="{ paddingLeft: `${r.depth * 16}px` }" style="display: flex; align-items: center">
        <button v-if="r.expandable" type="button" class="fchev" :class="{ open: r.isOpen }" :aria-label="r.isOpen ? t('收起') : t('展开')" @click="toggle(r)"><LoaderCircle v-if="r.loading" class="spin" /><ChevronRight v-else /></button>
        <span v-else style="width: 16px; flex: none" />
        <button type="button" :class="['dp', { on: chosen === r.path, dis: r.state !== 'ok' }]" role="radio" :aria-checked="chosen === r.path" :disabled="r.state !== 'ok'" @click="chosen = r.path">
          <span :class="['radio', { on: chosen === r.path }]" /><Folder class="ficon dir" /><span class="trunc">{{ r.name }}</span>
          <span v-if="r.state === 'here'" class="here">{{ t("现在的位置") }}</span>
        </button>
      </div>
    </div>
    <div v-if="chosen !== null" class="dp-path">{{ t("移到 {path}", { path: target }) }}</div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" :disabled="chosen === null" @click="submit">{{ t("移动") }}</Btn>
    </template>
  </Dialog>
</template>
