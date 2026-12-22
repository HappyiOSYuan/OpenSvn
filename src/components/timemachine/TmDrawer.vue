<script setup lang="ts">
import { t } from "../../i18n";
import { Trash2 } from "lucide-vue-next";
import { nextTick, ref, watch } from "vue";
import { useTmStore } from "../../stores/timemachine";
import { useStashStore } from "../../stores/stash";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import StashConfirm from "../stash/StashConfirm.vue";
import StashList from "../stash/StashList.vue";
import StashResult from "../stash/StashResult.vue";
import TmConfirm from "./TmConfirm.vue";
import TmList from "./TmList.vue";
import TmResult from "./TmResult.vue";
import TmUndo from "./TmUndo.vue";
import { whenLabel } from "./tmUtil";
import "../../styles/timemachine.css";

/**
 * 时光机抽屉（redesign-full 3.10，tm handoff 2）：352 宽（960：300），画布让位不覆盖。
 * 列表、恢复确认、撤销更新、结果在抽屉里换步（向前从右进 16px，返回从左进）。
 * 非模态：打开时工作区仍可操作。Esc：步骤视图先回到列表，列表时关闭抽屉；恢复进行中无效。
 */
const tm = useTmStore();
const st = useStashStore();

/** 关闭后再保留内容 300ms，让宽度收起的动画里内容还在。 */
const rendered = ref(tm.open);
let hideTimer = 0;
let lastFocus: HTMLElement | null = null;
watch(
  () => tm.open,
  async (o) => {
    window.clearTimeout(hideTimer);
    if (o) {
      rendered.value = true;
      lastFocus = document.activeElement as HTMLElement | null;
      await nextTick();
      // 打开时焦点进入搜索框；没有搜索框（空列表）就留在抽屉上
      window.setTimeout(() => document.querySelector<HTMLElement>(".tm-search input")?.focus({ preventScroll: true }), 120);
    } else {
      hideTimer = window.setTimeout(() => (rendered.value = false), 320);
      const back = document.querySelector<HTMLElement>("[data-tm-button]") ?? lastFocus;
      back?.focus?.({ preventScroll: true });
    }
  },
);

function onKey(e: KeyboardEvent) {
  if (e.key !== "Escape" || tm.busy || st.busy) return;
  if (document.querySelector(".dlg-root")) return;
  e.stopPropagation();
  if (tm.tab === "stash") {
    if (st.step !== "list") st.back();
    else tm.close();
  } else if (tm.step !== "list") tm.back();
  else tm.close();
}
</script>

<template>
  <aside :class="['tm-drawer', { open: tm.open }]" :aria-label="t('时光机和贮藏')" :inert="!tm.open || undefined" @keydown="onKey">
    <div v-if="rendered" class="tm-in">
      <Transition :name="tm.dir === 'back' ? 'tm-stepb' : 'tm-stepf'" mode="out-in">
        <StashConfirm v-if="tm.tab === 'stash' && st.step === 'confirm' && st.detail" key="s-confirm" />
        <StashResult v-else-if="tm.tab === 'stash' && st.step === 'result' && st.result" key="s-result" />
        <StashList v-else-if="tm.tab === 'stash'" key="s-list" />
        <TmList v-else-if="tm.tab === 'tm' && tm.step === 'list'" key="list" />
        <TmConfirm v-else-if="tm.step === 'confirm' && tm.current && tm.detail" key="confirm" />
        <TmUndo v-else-if="tm.step === 'undo' && tm.current" key="undo" />
        <TmResult v-else-if="tm.step === 'result' && tm.result" key="result" />
        <TmList v-else key="list2" />
      </Transition>
    </div>
  </aside>

  <ConfirmDialog
    :open="!!tm.deleting"
    :title="t('删除这条快照？')"
    :desc="tm.deleting ? t('「{title}」（{n}）删除后，里面的 {files_count} 个文件无法再从时光机恢复。工作副本里的文件不受影响。', { title: tm.deleting.title, n: whenLabel(tm.deleting.created_at), files_count: tm.deleting.files_count }) : ''"
    :icon="Trash2"
    :confirm-label="t('删除快照')"
    :busy="tm.deleteBusy"
    @confirm="tm.confirmDelete()"
    @close="tm.deleting = null"
  />

  <ConfirmDialog
    :open="!!st.deleting"
    :title="t('删除这条贮藏？')"
    :desc="st.deleting ? t('「{name}」（{n}，{files_count} 个文件）删除后无法恢复，里面的改动会丢失。工作副本里的文件不受影响。', { name: st.deleting.name, n: whenLabel(st.deleting.created_at), files_count: st.deleting.files_count }) : ''"
    :icon="Trash2"
    :confirm-label="t('删除贮藏')"
    :busy="st.deleteBusy"
    @confirm="st.confirmDelete()"
    @close="st.deleting = null"
  />
</template>
