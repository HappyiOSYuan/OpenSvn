<script setup lang="ts">
import { t } from "../../../i18n";
import { CopyPlus } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { useFilesStore } from "../../../stores/files";
import { checkName, joinPath, nameOf, parentOf } from "../../../utils/files";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";
import "../../../styles/repo.css";

const props = defineProps<{ wc: string; path: string }>();
const files = useFilesStore();
const item = computed(() => files.findItem(props.wc, props.path));
const dir = parentOf(props.path);
const input = ref<HTMLInputElement | null>(null);
const name = ref("");
const busy = ref(false);

function suggest(): string {
  const n = nameOf(props.path);
  const dot = n.lastIndexOf(".");
  return item.value?.kind === "dir" || dot < 1 ? `${n}V2` : `${n.slice(0, dot)}V2${n.slice(dot)}`;
}
onMounted(() => {
  name.value = suggest();
  requestAnimationFrame(() => {
    const el = input.value;
    if (!el) return;
    el.focus();
    const dot = item.value?.kind === "dir" ? -1 : name.value.lastIndexOf(".");
    el.setSelectionRange(0, dot > 0 ? dot : name.value.length);
  });
});
const siblings = computed(() => (files.of(props.wc).dirs[dir]?.items ?? []).map((i) => i.name));
const check = computed(() => checkName(name.value.trim(), "", siblings.value));
async function submit() {
  if (busy.value || check.value.kind === "error") return;
  busy.value = true;
  const to = joinPath(dir, name.value.trim());
  const from = props.path;
  files.closeDialog();
  await files.copyInWc(props.wc, from, to);
}
</script>

<template>
  <Dialog :open="true" :title="t('复制 {name}', { name: nameOf(path) })" :icon="CopyPlus" :width="484" @close="files.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("在工作副本里复制一份，带着历史（svn copy）。提交后，新文件的历史能追到原来的文件。") }}</p>
    <div class="rb-dlg" style="margin-top: 12px">
      <div class="fld">
        <label for="wcc-name">{{ t("名称") }}</label>
        <div>
          <div :class="['inp', 'path', { err: check.kind === 'error' }]">
            <span class="mono" style="font: 12px var(--mono); color: var(--ink-3); flex: none">{{ dir ? `${dir}/` : "./" }}</span>
            <input id="wcc-name" ref="input" v-model="name" type="text" spellcheck="false" :aria-label="t('新名称')" @keydown.enter.prevent="submit" />
          </div>
          <div v-if="check.kind === 'error'" class="fh" style="color: var(--c-conf)">{{ check.text }}</div>
        </div>
      </div>
      <div class="note"><span>{{ t("提交前都可以撤销，撤销会删掉复制出来的文件。") }}</span></div>
    </div>
    <template #footer>
      <Btn variant="out" @click="files.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="busy" :disabled="check.kind === 'error' || !name.trim()" @click="submit">{{ t("复制") }}</Btn>
    </template>
  </Dialog>
</template>
