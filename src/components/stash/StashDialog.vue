<script setup lang="ts">
import { t, listText } from "../../i18n";
import { Check, ChevronDown, Layers, Package } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import { useClStore } from "../../stores/changelist";
import { useStashStore, type StashScope } from "../../stores/stash";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { useWsViewStore } from "../../stores/wsView";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import SnapNote from "../timemachine/SnapNote.vue";
import { fileNameOf } from "../timemachine/tmUtil";

/** 贮藏对话框（handoff 2.5，484 宽）：范围、名称、是否包括未跟踪文件、将贮藏的清单。 */
const st = useStashStore();
const cl = useClStore();
const wc = useWcStore();
const ws = useWorkspaceStore();
const view = useWsViewStore();
const d = st.dialog;

const info = computed(() => st.dialogScope);
const take = computed(() => info.value.take);
const baseRev = computed(() => wc.snap(ws.currentPath)?.revision ?? null);
const selCount = computed(() => view.selected.length);
const groupMenu = ref(false);
const nameEl = ref<HTMLInputElement | null>(null);

const scopeOptions = computed(() => [
  { value: "all" as StashScope, label: t("全部改动") },
  { value: "sel" as StashScope, label: selCount.value || d.ids.length ? t("选中的文件 {n}", { n: d.scope === "sel" && d.ids.length ? d.ids.length : selCount.value }) : t("选中的文件"), disabled: !selCount.value && !(d.scope === "sel" && d.ids.length), title: !selCount.value && !(d.scope === "sel" && d.ids.length) ? t("先在列表里选中文件") : undefined },
  { value: "group" as StashScope, label: t("分组"), disabled: !cl.names.length, title: !cl.names.length ? t("还没有分组") : undefined },
]);
function setScope(s: StashScope) {
  if (s === "sel" && d.scope !== "sel") d.ids = [...view.selected];
  st.setScope(s);
}
const untrackedDisabled = computed(() => d.scope === "group");
const excluded = computed(() => {
  const i = info.value;
  const out: string[] = [];
  if (i.conf) out.push(t("{conf} 个冲突文件", { conf: i.conf }));
  if (i.dirs) out.push(t("{dirs} 个目录属性改动", { dirs: i.dirs }));
  if (i.miss) out.push(t("{miss} 个缺失文件", { miss: i.miss }));
  if (i.unt && !(d.untracked && d.scope !== "group")) out.push(t("{unt} 个未跟踪文件", { unt: i.unt }));
  return out;
});
const ST_ACT: Record<string, string> = { get A() { return t("取回时重新加入"); }, get U() { return t("取回时放回，保持未跟踪"); } };
function tagOf(s: { status: string; status_code?: string }): string {
  const c = s.status_code || s.status;
  return c === "added" ? ST_ACT.A : c === "unversioned" ? ST_ACT.U : "";
}
const stats = (p: string) => wc.snap(ws.currentPath)?.stats[p] ?? null;

watch(
  () => d.open,
  async (o) => {
    groupMenu.value = false;
    if (o) {
      await nextTick();
      window.setTimeout(() => nameEl.value?.focus(), 80);
    }
  },
);
function onSubmit() {
  if (d.busy || !take.value.length) return;
  void st.save();
}
</script>

<template>
  <Dialog :open="d.open" :title="t('贮藏改动')" :width="484" :icon="Package" :closable="!d.busy" @close="st.closeDialog()">
    <div class="dlg-st">
      <p class="dlg-p">{{ baseRev ? t("把这些改动存到本机，工作副本里的这些文件回到基准版本 r{rev}。之后可以随时取回。", { rev: baseRev }) : t("把这些改动存到本机，工作副本里的这些文件回到基准版本。之后可以随时取回。") }}</p>
      <div class="fld">
        <label>{{ t('范围') }}</label>
        <Seg :options="scopeOptions" :model-value="d.scope" @update:model-value="setScope" />
      </div>
      <div v-if="d.scope === 'group'" class="fld">
        <label>{{ t('分组') }}</label>
        <div style="position: relative; justify-self: start">
          <button type="button" class="sel-btn" aria-haspopup="menu" :aria-expanded="groupMenu" @click="groupMenu = !groupMenu"><Layers class="ic gi" />{{ d.gid }}<ChevronDown class="ic" /></button>
          <div v-if="groupMenu" class="menu-pop" role="menu" style="left: 0; right: auto; top: 34px; width: 260px">
            <button v-for="g in cl.names" :key="g" type="button" class="side-menu-item" role="menuitem" @click="st.setGroup(g); groupMenu = false">
              <Layers class="ic" /><span class="m-t">{{ g }}<span class="m-s">{{ t('{n} 个可贮藏', { n: st.groupTakeCount(g) }) }}</span></span><Check v-if="g === d.gid" class="ic menu-check" />
            </button>
          </div>
        </div>
      </div>
      <div class="fld">
        <label for="st-name">{{ t('名称') }}</label>
        <input id="st-name" ref="nameEl" v-model="d.name" class="inp" maxlength="80" @input="d.touched = true" @keydown.enter.prevent="onSubmit" />
      </div>
      <button type="button" :class="['opt', { dis: untrackedDisabled }]" role="checkbox" :aria-checked="d.untracked && !untrackedDisabled" :disabled="untrackedDisabled" @click="d.untracked = !d.untracked">
        <span :class="['cb', { on: d.untracked && !untrackedDisabled, dis: untrackedDisabled }]"><Check v-if="d.untracked && !untrackedDisabled" class="ic inv xs" /></span>
        <span>{{ t('包括未跟踪文件') }}<small>{{ untrackedDisabled ? t("分组里只有已加入版本控制的文件") : t("贮藏后从磁盘上移走，取回时放回原处") }}</small></span>
      </button>
      <div class="flist-h">{{ t('将贮藏 {n} 个文件', { n: take.length }) }}</div>
      <div class="dlg-files st-fl">
        <div v-for="s in take" :key="s.path" class="mfile">
          <span class="trunc mono">{{ fileNameOf(s.path) }}</span>
          <span v-if="tagOf(s)" class="why2">{{ tagOf(s) }}</span>
          <span v-else-if="stats(s.path)" class="num"><span class="a-c">+{{ stats(s.path)!.added }}</span><span class="d-c">−{{ stats(s.path)!.removed }}</span></span>
        </div>
        <div v-if="!take.length" class="mfile"><span class="why2" style="margin: 0">{{ t('这个范围里没有可贮藏的改动') }}</span></div>
      </div>
      <SnapNote v-if="excluded.length" kind="plain" icon="info">{{ t('不会贮藏：{list}。它们留在工作副本里。', { list: listText(excluded) }) }}</SnapNote>
      <SnapNote v-if="d.fail" kind="red">
        {{ t('贮藏没有存好，工作副本没有变化。') }}<span class="tm-err-raw mono selectable">{{ d.fail }}</span>
      </SnapNote>
      <SnapNote v-else icon="info">{{ t('贮藏存在本机，不会上传。和时光机的快照放在一起，但不会按保留时长清理，删除它才会释放空间。') }}</SnapNote>
    </div>
    <template #footer>
      <Btn variant="out" :disabled="d.busy" @click="st.closeDialog()">{{ t('取消') }}</Btn>
      <Btn variant="primary" :loading="d.busy" :disabled="!take.length" @click="onSubmit">{{ d.fail ? t("重试") : t("贮藏 {n} 个文件", { n: take.length }) }}</Btn>
    </template>
  </Dialog>
</template>
