<script setup lang="ts">
import { t, clauses } from "../../i18n";
import { Check, Clock, FileWarning, Trash2, TriangleAlert, Undo2 } from "lucide-vue-next";
import { computed } from "vue";
import type { SnapshotFile, SnapshotSummary } from "../../api/types";
import { useMergeStore } from "../../stores/merge";
import { useTmStore } from "../../stores/timemachine";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { categoryOf } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import { olderConflicts } from "../../utils/upf";
import { badgeOf, fileNameOf, hm, kindPrefix, KIND_ICON, sizeText, snapTitle } from "./tmUtil";

/** 一条快照：未展开是三行的行，展开后浮成卡（文件行 + 底栏）。 */
const props = defineProps<{ s: SnapshotSummary }>();
const tm = useTmStore();
const mg = useMergeStore();
const wc = useWcStore();
const ws = useWorkspaceStore();

const conflictN = computed(() => {
  const all = (wc.snap(ws.currentPath)?.items ?? []).filter((x) => categoryOf(x) === "conflict").map((x) => x.path);
  // 撤销更新：这次更新自己留下的冲突不挡，只挡更早的
  return props.s.kind === "update" ? olderConflicts(all, props.s.paths ?? [], props.s.update?.conflicts ?? []).length : all.length;
});
const names = computed(() => {
  const s = props.s;
  if (s.kind === "switch" && s.switch) return t("{n} r{from_rev} 切走前的本地改动", { n: s.switch.from_url.split("/").slice(-2).join("/"), from_rev: s.switch.from_rev });
  if (s.kind === "update" && s.update) return t("更新前 r{from_rev}，{local_changed} 个文件有本地改动", { from_rev: s.update.from_rev, local_changed: s.update.local_changed });
  return clauses(s.paths.map(fileNameOf));
});
const mono = computed(() => !(props.s.kind === "update" && props.s.update) && !(props.s.kind === "switch" && props.s.switch));
const undoWord = computed(() => (props.s.kind === "switch" ? t("撤销切换") : props.s.kind === "merge" ? t("撤销合并") : t("撤销更新")));
function doUndo() {
  if (props.s.kind === "merge") mg.askUndo(props.s.id);
  else tm.goUndo();
}
const checkedN = computed(() => {
  const d = tm.details[props.s.id];
  const sel = new Set(tm.checked[props.s.id] ?? []);
  return d ? d.files.filter((f) => f.stored && sel.has(f.path)).length : 0;
});
const isChecked = (f: SnapshotFile) => (tm.checked[props.s.id] ?? []).includes(f.path);

function fileKey(e: KeyboardEvent, f: SnapshotFile) {
  if (e.key === " ") {
    e.preventDefault();
    if (f.stored) tm.toggleCheck(props.s.id, f.path);
  } else if (e.key === "Enter") {
    e.preventDefault();
    tm.selectFile(f.path);
  }
}
</script>

<template>
  <div :class="['snap', { open: tm.expanded === s.id }]" :data-snap="s.id">
    <div class="snap-r" role="button" tabindex="0" :data-id="s.id" :aria-expanded="tm.expanded === s.id" @click="tm.expand(s.id)">
      <span class="si"><component :is="KIND_ICON[s.kind]" /></span>
      <div class="tm-sb">
        <div class="t1"><span class="trunc">{{ snapTitle(s).text }}</span><span class="tm">{{ hm(s.created_at) }}</span></div>
        <div :class="['t2 trunc', { prose: !mono }]">{{ names }}</div>
        <div class="t3">
          <span>{{ t('{n}{files_count} 个文件，{n2}', { n: kindPrefix(s), files_count: s.files_count, n2: sizeText(s.bytes) }) }}</span>
          <span v-if="s.unsaved_count" class="tag mod sm"><FileWarning class="ic" />{{ t('{unsaved_count} 个未存快照', { unsaved_count: s.unsaved_count }) }}</span>
          <span v-else-if="s.changed_later_count" class="tag mod sm"><Clock class="ic" />{{ t('{changed_later_count} 个文件后来改过', { changed_later_count: s.changed_later_count }) }}</span>
        </div>
      </div>
    </div>
    <div class="snap-x">
      <div>
        <template v-if="tm.details[s.id]">
          <div
            v-for="f in tm.details[s.id].files"
            :key="f.path"
            :class="['sf', { sel: tm.expanded === s.id && tm.pvFile === f.path, uns: !f.stored }]"
            tabindex="0"
            :title="f.path"
            @click="tm.selectFile(f.path)"
            @keydown="fileKey($event, f)"
          >
            <span v-if="!s.undoable" :class="['cb', { on: f.stored && isChecked(f), dis: !f.stored }]" role="checkbox" :aria-checked="f.stored && isChecked(f)" :aria-disabled="!f.stored" @click.stop="f.stored && tm.toggleCheck(s.id, f.path)"><Check v-if="f.stored && isChecked(f)" class="ic" /></span>
            <span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span>
            <span class="nm trunc">{{ fileNameOf(f.path) }}</span>
            <span class="sf-m">
              <span v-if="f.changed_later" class="lt"><Clock class="ic" />{{ t('后来改过') }}</span>
              <span class="muted">{{ sizeText(f.size) }}</span>
            </span>
          </div>
          <div v-if="s.undoable && conflictN" class="snap-warn"><TriangleAlert class="ic" />{{ s.kind === "update" ? t("有 {n} 个更早的冲突还没解决，解决后才能{undo}。", { n: conflictN, undo: undoWord }) : t("有 {n} 个冲突还没解决，解决后才能{undo}。", { n: conflictN, undo: undoWord }) }}</div>
          <div class="snap-f">
            <Btn variant="ghost" size="xs" @click="tm.askDelete(s)"><Trash2 />{{ t('删除') }}</Btn>
            <span class="tm-sp" />
            <Btn v-if="s.undoable" variant="primary" size="xs" :disabled="conflictN > 0" @click="doUndo"><Undo2 />{{ undoWord }}</Btn>
            <Btn v-else variant="primary" size="xs" :disabled="checkedN === 0" @click="tm.goConfirm()">{{ t('恢复所选（{checkedN}）', { checkedN }) }}</Btn>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
