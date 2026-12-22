<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, clauses } from "../../i18n";
import { ArchiveRestore, ArrowDownToLine, Clock, GitBranch } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import type { RestoreChoice } from "../../api/types";
import { useBranchStore } from "../../stores/branch";
import { useTmStore } from "../../stores/timemachine";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { categoryOf } from "../../utils/wc";
import { olderConflicts, CHOICE_LABEL } from "../../utils/upf";
import { useUpfStore } from "../../stores/upf";
import { trashName } from "../../utils/conflict";
import { refOf } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import SnapNote from "./SnapNote.vue";
import TmHead from "./TmHead.vue";
import { badgeOf, fileNameOf, hm } from "./tmUtil";

/** 撤销更新确认（tm handoff 2.8）：说清楚会做哪两件事，初始焦点在「返回」，Enter 不会直接撤销。 */
const tm = useTmStore();
const wc = useWcStore();
const upf = useUpfStore();
const ws = useWorkspaceStore();
const br = useBranchStore();
const root = ref<HTMLElement | null>(null);
const isSwitch = computed(() => tm.current?.kind === "switch");
const fromRef = computed(() => refOf(snap.value.switch?.from_url ?? ""));
const toRef = computed(() => refOf(snap.value.switch?.to_url ?? ""));

const snap = computed(() => tm.current!);
const files = computed(() => tm.detail?.files ?? []);
/** 撤销切换：切换之后又改过的文件，每个选「保留当前」或「用快照覆盖」。 */
const later = computed(() => files.value.filter((f) => f.stored && f.changed_later));
const direct = computed(() => files.value.filter((f) => !(f.stored && f.changed_later)));
const choiceText = computed(() => clauses(choiceRows.value.map((r) => `${r.f.path.split("/").pop()} ${CHOICE_LABEL[r.c]}`)));
const options: { value: RestoreChoice; label: string }[] = [
  { value: "keep", get label() { return t("保留当前"); } },
  { value: "overwrite", get label() { return t("用快照覆盖"); } },
];
const writeCount = computed(() => direct.value.length + later.value.filter((f) => tm.choices[f.path] === "overwrite").length);
function undo() {
  const ch: Record<string, RestoreChoice> = {};
  for (const f of later.value) if (tm.choices[f.path] === "overwrite") ch[f.path] = "overwrite";
  void br.undoSwitch(snap.value.id, ch);
}
const from = computed(() => snap.value.update?.from_rev ?? snap.value.base_rev);
const to = computed(() => snap.value.update?.to_rev ?? from.value);
const host = computed(() => {
  try {
    return new URL(ws.current?.url ?? "").host;
  } catch {
    return t("服务器");
  }
});
const conflictPaths = computed(() => (wc.snap(ws.currentPath)?.items ?? []).filter((s) => categoryOf(s) === "conflict").map((s) => s.path));
/** 撤销切换：任何冲突都挡着。撤销更新：这次更新自己留下的冲突不挡（本地内容在快照里），只挡更早的。 */
const conflicts = computed(() => (isSwitch.value ? conflictPaths.value.length : olderConflicts(conflictPaths.value, files.value.map((f) => f.path), snap.value.update?.conflicts ?? []).length));
/** 这次更新留下的、还没解决的冲突：撤销会丢掉已经做的冲突处理。 */
const ownOpen = computed(() => (isSwitch.value ? 0 : conflictPaths.value.length - conflicts.value));
const run = computed(() => (ws.currentPath ? upf.runOfSnap(ws.currentPath, snap.value.id) : null));
const choiceRows = computed(() => (run.value ? run.value.pf.files.filter((f) => run.value!.choices[f.path] !== "later").map((f) => ({ f, c: run.value!.choices[f.path] })) : []));
const range = computed(() => (to.value - from.value <= 1 ? `r${to.value}` : t("r{n} 至 r{n2}", { n: from.value + 1, n2: to.value })));

onMounted(async () => {
  for (const k of Object.keys(tm.choices)) delete tm.choices[k];
  for (const f of later.value) tm.choices[f.path] = "keep";
  await nextTick();
  root.value?.querySelector<HTMLElement>(later.value.length ? ".rf .seg button.on" : ".tm-back")?.focus();
});
</script>

<template>
  <div v-if="isSwitch" ref="root" class="tm-step">
    <TmHead :title="t('撤销 {n} 的切换', { n: hm(snap.created_at) })" :sub="t('从 {full} 切到 {full2}', { full: fromRef.full, full2: toRef.full })" />
    <div class="tm-scroll tm-pad">
      <div class="tm-day">{{ t('会做这两件事') }}</div>
      <div class="rf plain">
        <div class="t"><GitBranch class="ic" />{{ t('工作副本回到 {full} r{rev}', { full: fromRef.full, rev: snap.switch?.from_rev ?? snap.base_rev }) }}</div>
        <p>{{ t('用 svn switch 切回原来的位置，服务器上的内容不受影响。') }}</p>
      </div>
      <div class="rf plain">
        <div v-if="direct.length" class="t"><ArchiveRestore class="ic" />{{ t('写回切换前 {writeCount} 个文件的本地改动', { writeCount }) }}</div>
        <div v-else class="t"><ArchiveRestore class="ic" />{{ t('写回切换前的本地改动') }}</div>
        <p v-if="direct.length">{{ t('切换时存了这些文件的快照，写回后回到切换前的样子。') }}</p>
        <p v-else>{{ t('这些文件切换之后又改过，按下面的选择处理：保留当前，或用切换时的快照覆盖。') }}</p>
        <div v-for="f in direct" :key="f.path" class="rfl flush" :title="f.path"><span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span><span class="trunc">{{ fileNameOf(f.path) }}</span></div>
      </div>
      <template v-if="later.length">
        <div class="tm-day">{{ t('切换之后又改过（{n}）', { n: later.length }) }}</div>
        <div v-for="f in later" :key="f.path" class="rf">
          <div class="t">
            <span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span>
            <span class="trunc">{{ fileNameOf(f.path) }}</span>
            <span class="tag mod sm tm-ml"><Clock class="ic" />{{ t('后来改过') }}</span>
          </div>
          <p>
            <T k="{time} 切换后，{changed} 又改过这个文件{stats}。" :params="{ time: hm(snap.created_at), changed: f.changed_at ? hm(f.changed_at) : t('之后') }"><template #stats><template v-if="f.current_stats">{{ t('，现在相对基准 ') }}<span class="a-c">+{{ f.current_stats.added }}</span> <span class="d-c">−{{ f.current_stats.removed }}</span></template></template></T>
          </p>
          <div class="rf-row">
            {{ t('处理方式') }}
            <Seg :options="options" :model-value="tm.choices[f.path] ?? 'keep'" @update:model-value="tm.choices[f.path] = $event" />
          </div>
          <SnapNote v-if="tm.choices[f.path] === 'overwrite'" class="rf-note">{{ t('覆盖前会把当前内容另存为一条新快照。') }}</SnapNote>
        </div>
      </template>
      <div class="tm-notes">
        <SnapNote icon="info">{{ host ? t("需要连接服务器 {host}。切换之后你在其他文件里的改动会保留。", { host }) : t("需要连接服务器。切换之后你在其他文件里的改动会保留。") }}</SnapNote>
        <SnapNote v-if="conflicts" kind="warn">{{ t('有 {conflicts} 个冲突还没解决，解决后才能撤销切换。', { conflicts }) }}</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn class="tm-back" variant="out" size="sm" @click="tm.back()">{{ t('返回') }}</Btn>
      <Btn variant="primary" size="sm" :disabled="conflicts > 0" @click="undo">{{ t('撤销切换') }}</Btn>
    </div>
  </div>
  <div v-else ref="root" class="tm-step">
    <TmHead :title="t('撤销 {n} 的更新', { n: hm(snap.created_at) })" :sub="t('更新前 r{from}，{files_count} 个文件有本地改动', { from, files_count: snap.update?.local_changed ?? snap.files_count })" />
    <div class="tm-scroll tm-pad">
      <div class="tm-day">{{ t('会做这两件事') }}</div>
      <div class="rf plain">
        <div class="t"><ArrowDownToLine class="ic" />{{ t('工作副本回到 r{from}', { from }) }}</div>
        <p>{{ t('{n} 收到的 {range} 会从工作副本里撤掉，服务器上的提交不受影响。', { n: hm(snap.created_at), range }) }}</p>
      </div>
      <div class="rf plain">
        <div class="t"><ArchiveRestore class="ic" />{{ t('写回更新前 {n} 个文件的本地改动', { n: files.length }) }}</div>
        <p>{{ t('更新时 svn 合并过它们，写回后回到更新前的样子。') }}</p>
        <div v-for="f in files" :key="f.path" class="rfl flush" :title="f.path"><span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span><span class="trunc">{{ fileNameOf(f.path) }}</span></div>
      </div>
      <div class="tm-notes">
        <SnapNote icon="info">{{ host ? t("需要连接服务器 {host}。更新之后你在其他文件里的改动会保留。", { host }) : t("需要连接服务器。更新之后你在其他文件里的改动会保留。") }}</SnapNote>
        <SnapNote v-if="ownOpen" kind="warn">{{ t('这次更新留下了 {ownOpen} 个冲突，还没解决的和已经做的冲突处理都会丢掉，这些文件回到更新前你的内容。', { ownOpen }) }}</SnapNote>
        <SnapNote v-if="choiceRows.length" kind="plain">{{ choiceRows.some((r) => r.c === "server") ? t("更新时你选过：{choices}。撤销后这些文件都回到更新前你的内容，包括移到{trashName}的那几个。", { choices: choiceText, trashName: trashName() }) : t("更新时你选过：{choices}。撤销后这些文件都回到更新前你的内容。", { choices: choiceText }) }}</SnapNote>
        <SnapNote v-if="conflicts" kind="warn">{{ t('有 {conflicts} 个更早的冲突还没解决，解决后才能撤销更新。', { conflicts }) }}</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn class="tm-back" variant="out" size="sm" @click="tm.back()">{{ t('返回') }}</Btn>
      <Btn variant="primary" size="sm" :disabled="conflicts > 0" @click="tm.doUndoUpdate()">{{ t('撤销更新') }}</Btn>
    </div>
  </div>
</template>
