<script setup lang="ts">
import { t } from "../../i18n";
import { ArrowDownToLine, Archive, Check, ChevronDown, GitCompare, TriangleAlert } from "lucide-vue-next";
import { computed, onBeforeUnmount, ref } from "vue";
import { useRouter } from "vue-router";
import type { PreflightChoice } from "../../api/types";
import { useNarrow } from "../../composables/useNarrow";
import { useUpfStore } from "../../stores/upf";
import { trashName } from "../../utils/conflict";
import { CHOICE_LABEL } from "../../utils/upf";
import PrecommitModal from "../commit/PrecommitModal.vue";
import Btn from "../ui/Btn.vue";
import UpfRow from "./UpfRow.vue";
import "../../styles/preflight.css";

/** 更新前冲突预告（2.5.0）：两组文件，每个文件三段选择，批量设，底部汇总。和提交前检查、合并是同一种浮层。 */
const upf = useUpfStore();
const router = useRouter();
const narrow = useNarrow();
const p = upf.panel;

const total = computed(() => upf.files.length);
const ns = computed(() => p.sel.length);
const target = computed(() => p.pf?.target ?? 0);
const old = computed(() => p.pf?.old_conflicts ?? { count: 0, paths: [] });
const trashN = computed(() => upf.files.filter((f) => upf.choiceOf(f) === "server" && f.hint !== "property" && f.hint !== "local_delete_server_edit").length);
const title = computed(() => t("更新到 r{n} 之前：{n2} 个文件两边都改了", { n: target.value, n2: total.value }));
const others = computed(() => p.pf?.other_incoming ?? 0);
const versions = computed(() => (p.pf ? Math.max(1, p.pf.target - p.pf.base) : 0));
const sub = computed(() => t("服务器上的 {n} 个新版本也改了你本地改过的文件。可以先定好每个文件以哪边为准；不定的照常更新，有冲突再去冲突页处理。", { n: versions.value }));

// ---- 批量设 ----
const menu = ref<{ x: number; y: number } | null>(null);
function toggleMenu(e: MouseEvent) {
  if (menu.value) return closeMenu();
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  menu.value = { x: Math.max(8, Math.min(r.right - 260, window.innerWidth - 268)), y: r.bottom + 6 };
  document.addEventListener("mousedown", onDoc, true);
  document.addEventListener("keydown", onKey, true);
}
function closeMenu() {
  menu.value = null;
  document.removeEventListener("mousedown", onDoc, true);
  document.removeEventListener("keydown", onKey, true);
}
function onDoc(e: MouseEvent) {
  if (!(e.target as HTMLElement).closest(".upf-menu, .upf-bat")) closeMenu();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    closeMenu();
  }
}
onBeforeUnmount(closeMenu);
function pick(c: PreflightChoice) {
  upf.batch(c);
  closeMenu();
}
const batchNote = (c: PreflightChoice) => {
  const n = upf.skipped(c);
  return n ? t("{n} 个文件不能选这一项，保持原来的选择", { n }) : "";
};
const modeOrder: PreflightChoice[] = ["later", "local", "server"];

function goConflicts() {
  upf.cancel();
  void router.push("/conflict");
}
function onClose() {
  if (menu.value) closeMenu();
  else upf.cancel();
}
const half = computed(() => ns.value > 0 && ns.value < total.value);
</script>

<template>
  <PrecommitModal :open="p.open" :title="title" :sub="sub" tone="info" :width="narrow ? 760 : 800" :narrow="narrow" :card-class="p.leaving ? 'upfs to-pod' : 'upfs'" closable @close="onClose">
    <template #icon><GitCompare class="ic" /></template>
    <div class="upf-tb">
      <span :class="['cb', { on: ns === total && total > 0, half }]" role="checkbox" :aria-checked="half ? 'mixed' : ns === total" tabindex="0" :title="t('全选')" @click="upf.toggleAll()" @keydown.enter.prevent="upf.toggleAll()" @keydown.space.prevent="upf.toggleAll()"><Check v-if="ns === total && total > 0" class="ic" /></span>
      <span class="upf-tbl">{{ ns ? t("已选 {ns} 个", { ns }) : t("{total} 个文件", { total }) }}</span>
      <span style="flex: 1" />
      <Btn class="upf-bat" variant="out" size="sm" aria-haspopup="menu" :aria-expanded="!!menu" @click="toggleMenu">{{ ns ? t("把选中的 {ns} 个设为", { ns }) : t("全部设为") }}<ChevronDown /></Btn>
    </div>
    <div class="upf-b">
      <div v-if="old.count" class="upf-old">
        <TriangleAlert />
        <span>{{ t('还有 {n} 个旧冲突没解决，这次更新会跳过它们', { n: old.count }) }}</span>
        <Btn variant="link" size="xs" @click="goConflicts">{{ t('去解决') }}</Btn>
      </div>
      <template v-if="upf.risk.length">
        <div class="upf-gh"><span>{{ t('可能冲突') }}</span><span class="ct">{{ upf.risk.length }}</span><span class="sub">{{ t('两边改到了同一处，或者 svn 合并不了') }}</span></div>
        <UpfRow v-for="f in upf.risk" :key="f.path" :f="f" :narrow="narrow" />
      </template>
      <template v-if="upf.calm.length">
        <div class="upf-gh"><span>{{ t('多半能自动合并') }}</span><span class="ct">{{ upf.calm.length }}</span><span class="sub">{{ t('照常更新就行，看一眼') }}</span></div>
        <UpfRow v-for="f in upf.calm" :key="f.path" :f="f" :narrow="narrow" />
      </template>
      <div v-if="others" class="upf-oth">{{ t('另有 {others} 个文件只有服务器改过，会照常更新。', { others }) }}</div>
    </div>
    <template #footer>
      <div class="upf-foot">
        <div class="upf-fl">
          <div class="upf-sum">
            <span v-for="k in (['local', 'server', 'later'] as const)" :key="k" :class="['upf-s', k, { z: !upf.counts[k] }]"><i />{{ CHOICE_LABEL[k] }}<b>{{ upf.counts[k] }}</b></span>
          </div>
          <div class="upf-fn">
            <Archive />
            <span>{{ t('更新前先把这 {total} 个文件存进时光机。', { total }) }}<b v-if="trashN">{{ t('{trashN} 个文件的本地版本会先移到{trashName}。', { trashN, trashName: trashName() }) }}</b>{{ upf.expectConflicts ? t("预计还有 {expectConflicts} 个冲突。", { expectConflicts: upf.expectConflicts }) : t("预计没有冲突。") }}</span>
          </div>
        </div>
        <div class="upf-fr">
          <Btn variant="out" data-autofocus @click="upf.cancel()">{{ t('取消') }}</Btn>
          <Btn variant="primary" @click="upf.run()"><ArrowDownToLine />{{ t('更新到 r{target}', { target }) }}</Btn>
        </div>
      </div>
    </template>
  </PrecommitModal>
  <Teleport to="body">
    <Transition name="pop">
      <div v-if="menu" class="menu-pop upf-menu" role="menu" :style="{ left: menu.x + 'px', top: menu.y + 'px' }">
        <button v-for="c in modeOrder" :key="c" type="button" class="side-menu-item" role="menuitem" @click="pick(c)">
          <span class="m-t">{{ CHOICE_LABEL[c] }}<span v-if="batchNote(c)" class="m-s">{{ batchNote(c) }}</span></span>
        </button>
      </div>
    </Transition>
  </Teleport>
</template>
