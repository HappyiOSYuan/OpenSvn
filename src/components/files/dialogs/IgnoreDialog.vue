<script setup lang="ts">
import { t, listText } from "../../../i18n";
import { EyeOff } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import type { IgnoreChange, IgnoreMode } from "../../../api/types";
import { toCommandError } from "../../../api/svn";
import { useFilesStore } from "../../../stores/files";
import { extOf, nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";

const props = defineProps<{ wc: string; targets: string[]; mode: IgnoreMode }>();
const files = useFilesStore();
const mode = ref<IgnoreMode>(props.mode);
const preview = ref<IgnoreChange[]>([]);
const error = ref("");
const loading = ref(true);
const busy = ref(false);

const single = computed(() => props.targets.length === 1);
const kinds = computed(() => props.targets.map((t) => files.findItem(props.wc, t)));
const allDirs = computed(() => kinds.value.every((i) => i?.kind === "dir"));
const exts = computed(() => [...new Set(props.targets.map((t) => extOf(nameOf(t))))]);
/** A wildcard only makes sense for files that share one extension. */
const patternOk = computed(() => !allDirs.value && exts.value.length === 1 && exts.value[0] !== "" && kinds.value.every((i) => i?.kind !== "dir"));
const name = computed(() => (single.value ? nameOf(props.targets[0]) : t("{n} 项", { n: props.targets.length })));
const where = computed(() => {
  const dirs = [...new Set(props.targets.map((t) => parentOf(t)))];
  return dirs.length === 1 ? (dirs[0] === "" ? t("根目录", { ctx: "in" }) : t("{dir} 目录", { dir: dirs[0] })) : t("各自上级目录");
});

async function load() {
  loading.value = true;
  error.value = "";
  try {
    preview.value = await files.ignorePreview(props.wc, props.targets, mode.value);
  } catch (e) {
    preview.value = [];
    error.value = toCommandError(e).message;
  }
  loading.value = false;
}
watch(mode, load, { immediate: true });

const lines = (text: string) => text.split(/\r?\n/).filter((l) => l !== "");
async function submit() {
  busy.value = true;
  const targets = [...props.targets];
  const m = mode.value;
  files.closeDialog();
  await files.doIgnore(props.wc, targets, m);
}
const patternLabel = computed(() => t("忽略所有 *.{ext}", { ext: exts.value[0] }));
</script>

<template>
  <Dialog :open="true" :title="t('忽略 {name}', { name })" :icon="EyeOff" :width="520" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("规则写进{dir}的 svn:ignore。这是一处属性改动：要提交{dir}的属性改动后，别人检出时才会一起忽略。", { dir: where }) }}</p>
    <div v-if="!allDirs || patternOk">
      <button type="button" :class="['fopt', { on: mode === (allDirs ? 'dir' : 'file') }]" @click="mode = allDirs ? 'dir' : 'file'">
        <span :class="['radio', { on: mode === (allDirs ? 'dir' : 'file') }]" />
        <span><div class="ot">{{ allDirs ? t('只忽略这个目录') : single ? t('只忽略这个文件') : t('忽略这些文件') }}</div><div class="od mono">{{ single ? name : listText(targets.map(nameOf)) }}</div></span>
      </button>
      <button v-if="patternOk" type="button" :class="['fopt', { on: mode === 'pattern' }]" @click="mode = 'pattern'">
        <span :class="['radio', { on: mode === 'pattern' }]" />
        <span><div class="ot">{{ patternLabel }}</div><div class="od">{{ t("按扩展名，只在{dir}这一层生效。", { dir: where }) }}<span class="mono">*.{{ exts[0] }}</span></div></span>
      </button>
    </div>
    <div>
      <div class="fl-l">{{ t("{dir}的 svn:ignore", { dir: where }) }}</div>
      <div v-if="error" class="note red"><span>{{ error }}</span></div>
      <div v-for="c in preview" :key="c.dir" class="pdiff" style="margin-bottom: 8px">
        <div class="pcol"><div class="ph">{{ t("现在") }}</div><div class="pv"><div v-for="l in lines(c.before)" :key="l">{{ l }}</div><div v-if="!lines(c.before).length" class="none-t">{{ t("（没有规则）") }}</div></div></div>
        <div class="pcol"><div class="ph">{{ t("写入后") }}</div><div class="pv"><div v-for="l in lines(c.after)" :key="l" :class="{ add: c.added.includes(l) }">{{ l }}</div></div></div>
      </div>
      <div v-if="loading && !preview.length" class="none-t">{{ t("正在计算…") }}</div>
    </div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" :disabled="loading || !!error" @click="submit">{{ t("忽略", { ctx: "svn" }) }}</Btn>
    </template>
  </Dialog>
</template>
