<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, Pin } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import { useUptoStore } from "../../stores/upto";
import { monthDay } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/aftercommit.css";

/** 更新到指定版本（after-commit handoff 5.2，484 宽）：版本输入、最近的提交、命令和「停在 rN」的说明。 */
const up = useUptoStore();
const d = up.dlg;
const input = ref<HTMLInputElement | null>(null);
watch(
  () => d.open,
  async (o) => {
    if (!o) return;
    await nextTick();
    input.value?.focus();
    input.value?.select();
  },
);
const target = computed(() => up.parsed);
const label = computed(() => (up.canRun && target.value !== null ? t("更新到 r{rev}", { rev: target.value }) : t("更新")));
function onKey(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    if (up.canRun) void up.run();
    return;
  }
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  e.preventDefault();
  const list = d.recent;
  if (!list.length) return;
  const i = list.findIndex((r) => r.revision === up.parsed);
  const next = list[Math.min(list.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
  up.pick(next.revision);
}
</script>

<template>
  <Dialog :open="d.open" :title="t('更新到指定版本')" :width="484" :icon="Pin" @close="up.closeDialog()">
    <p class="dlg-desc" style="margin: 0">{{ t("整个工作副本换成那个版本的内容。本地改动会保留，并和那个版本合并。") }}</p>
    <div :class="['up-fld', { err: !!up.error }]">
      <label for="up-rev">{{ t("版本", { ctx: "rev" }) }}</label>
      <div class="ac-in"><span class="up-pf mono">r</span><input id="up-rev" ref="input" v-model="d.text" class="mono" inputmode="numeric" autocomplete="off" spellcheck="false" :aria-label="t('版本', { ctx: 'rev' })" :aria-invalid="!!up.error" @keydown="onKey" /></div>
      <span v-if="up.error" class="fe" role="alert"><CircleAlert />{{ up.error }}</span>
      <span v-else-if="up.hint" class="fh">{{ up.hint }}</span>
      <span v-else />
    </div>
    <div class="mg-sec">{{ t("最近的提交") }}</div>
    <div v-if="d.loading" class="up-list" aria-hidden="true"><div v-for="i in 4" :key="i" class="up-r"><span class="rd" /><Skeleton :w="36" /><Skeleton :w="`${[70, 54, 62, 48][i - 1]}%`" /><span /></div></div>
    <div v-else class="up-list" role="radiogroup" :aria-label="t('最近的提交')">
      <button v-for="r in d.recent" :key="r.revision" type="button" :class="['up-r', { on: up.parsed === r.revision }]" role="radio" :aria-checked="up.parsed === r.revision" @click="up.pick(r.revision)">
        <span class="rd" /><span class="rn">r{{ r.revision }}</span><span class="rm ell">{{ r.message.split("\n")[0] }}</span>
        <span class="rw">{{ r.revision === up.cur ? t('现在') : `${r.author}  ${monthDay(r.date)}` }}</span>
      </button>
      <div v-if="!d.recent.length" class="up-r" style="cursor: default"><span /><span /><span class="rw">{{ t("没有读到提交") }}</span><span /></div>
    </div>
    <div v-if="up.canRun" class="mg-cmd"><span>{{ t("将执行") }}</span><span class="mono">svn update -r {{ up.parsed }}</span></div>
    <div class="note info"><Pin class="ic" /><span>{{ t("更新后工作副本会停在 {rev}：服务器上之后的提交不会自动拿下来，直到你点「回到最新」。时光机会记下更新前的位置，可以撤销这次更新。", { rev: up.canRun ? `r${up.parsed}` : t('那个版本') }) }}</span></div>
    <template #footer>
      <Btn variant="out" @click="up.closeDialog()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :disabled="!up.canRun" @click="up.run()">{{ label }}</Btn>
    </template>
  </Dialog>
</template>
