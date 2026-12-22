<script setup lang="ts">
import { T } from "../../i18n/T";
import { t } from "../../i18n";
import { Clock } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import type { RestoreChoice } from "../../api/types";
import { useTmStore } from "../../stores/timemachine";
import { trashName } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import SnapNote from "./SnapNote.vue";
import TmHead from "./TmHead.vue";
import { actionText, badgeOf, fileNameOf, hm, verbOf } from "./tmUtil";

/** 恢复确认（tm handoff 2.4、2.5）：没有冲撞时一张清单，有「后来改过」的文件时每个文件一张琥珀卡片。 */
const tm = useTmStore();
const root = ref<HTMLElement | null>(null);

const snap = computed(() => tm.current!);
const later = computed(() => tm.laterFiles);
const direct = computed(() => tm.directFiles);
const verb = computed(() => verbOf(snap.value));
const noFiles = computed(() => ["delete_unversioned", "tree_conflict"].includes(snap.value.kind) && direct.value.every((f) => !f.exists_now));
const conflictKind = computed(() => snap.value.kind === "conflict" || snap.value.kind === "tree_conflict");
const n = computed(() => tm.restoreCount);

const options: { value: RestoreChoice; label: string }[] = [
  { value: "keep", get label() { return t("保留当前"); } },
  { value: "overwrite", get label() { return t("用快照覆盖"); } },
];

// 有冲撞时初始焦点在第一张卡片的「保留当前」（Enter 不会直接触发主按钮）；没有冲撞时在主按钮。
onMounted(async () => {
  await nextTick();
  const el = root.value?.querySelector<HTMLElement>(later.value.length ? ".rf .seg button.on" : ".tm-primary");
  el?.focus();
});
</script>

<template>
  <div ref="root" class="tm-step">
    <TmHead :title="t('恢复 {n} 的快照', { n: hm(snap.created_at) })" :sub="t('{title}之前', { title: snap.title })" :disabled="tm.busy !== ''" />
    <div class="tm-scroll tm-pad">
      <template v-if="later.length">
        <div class="tm-day">{{ t('后来改过（{n}）', { n: later.length }) }}</div>
        <div v-for="f in later" :key="f.path" :class="['rf', { focus: tm.pvFile === f.path }]" @click="tm.focusCollide(f.path)">
          <div class="t">
            <span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span>
            <span class="trunc">{{ fileNameOf(f.path) }}</span>
            <span class="tag mod sm tm-ml"><Clock class="ic" />{{ t('后来改过') }}</span>
          </div>
          <p>
            <T k="{time} {verb}后，{changed} 又改过{stats}。左边是两边的差异。" :params="{ time: hm(snap.created_at), verb, changed: f.changed_at ? hm(f.changed_at) : t('之后') }"><template #stats><template v-if="f.current_stats">{{ t('，现在相对基准 ') }}<span class="a-c">+{{ f.current_stats.added }}</span> <span class="d-c">−{{ f.current_stats.removed }}</span></template></template></T>
          </p>
          <div class="rf-row">
            {{ t('处理方式') }}
            <Seg :options="options" :model-value="tm.choices[f.path] ?? 'keep'" @update:model-value="tm.choices[f.path] = $event" />
          </div>
          <SnapNote v-if="tm.choices[f.path] === 'overwrite'" class="rf-note">{{ t('覆盖前会把当前内容另存为一条新快照。') }}</SnapNote>
        </div>
      </template>
      <div v-if="direct.length || !later.length" class="tm-day">{{ later.length ? t("可以直接恢复（{n}）", { n: direct.length }) : t("将恢复 {n} 个文件", { n: direct.length }) }}</div>
      <div v-for="f in direct" :key="f.path" class="rfl" :title="f.path">
        <span :class="['badge', badgeOf(f)[0]]">{{ badgeOf(f)[1] }}</span>
        <span class="trunc">{{ fileNameOf(f.path) }}</span>
        <span class="act">{{ actionText(f, snap.kind) }}</span>
      </div>
      <div class="tm-notes">
        <SnapNote kind="plain">
          <template v-if="noFiles">{{ t('这 {n} 个路径现在都没有文件，不会覆盖任何内容。{trashName}里的副本不受影响。', { n: direct.length, trashName: trashName() }) }}</template>
          <template v-else-if="later.length">{{ t('可以直接恢复的文件现在和快照写入后的样子一致，不会丢掉新的改动。') }}</template>
          <template v-else>{{ t('这 {n} 个文件现在和快照写入后的样子一致，不会丢掉新的改动。', { n: direct.length }) }}</template>
        </SnapNote>
        <SnapNote v-if="conflictKind" kind="plain">{{ t('恢复后是普通的本地修改，不会回到冲突状态。') }}</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn variant="out" size="sm" :disabled="tm.busy !== ''" @click="tm.back()">{{ t('返回') }}</Btn>
      <Btn class="tm-primary" variant="primary" size="sm" :loading="tm.busy === 'restore'" :disabled="n === 0 && tm.busy === ''" @click="tm.doRestore()">{{ tm.busy === "restore" ? t("正在恢复…") : t("恢复 {n} 个文件", { n }) }}</Btn>
    </div>
  </div>
</template>
