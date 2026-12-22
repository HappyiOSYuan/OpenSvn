<script setup lang="ts">
import { t } from "../../i18n";
import { Clock } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref } from "vue";
import type { RestoreChoice } from "../../api/types";
import { useStashStore } from "../../stores/stash";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Seg from "../ui/Seg.vue";
import SnapNote from "../timemachine/SnapNote.vue";
import { fileNameOf, hm, whenLabel } from "../timemachine/tmUtil";
import { statusBadge } from "./stashUtil";

/** 取回确认（handoff 2.6）：只在有冲撞时出现；每个冲撞文件一张琥珀卡片，其余是一张清单。 */
const st = useStashStore();
const tm = useTmStore();
const root = ref<HTMLElement | null>(null);
const d = computed(() => st.detail!);
const later = computed(() => st.collided);
const direct = computed(() => st.direct);
const n = computed(() => st.applyCount);
const options: { value: RestoreChoice; label: string }[] = [
  { value: "keep", get label() { return t("保留当前"); } },
  { value: "overwrite", get label() { return t("用贮藏覆盖"); } },
];
const action = (a: string) => (a === "write_add" ? t("写回并重新加入") : a === "write_untracked" ? t("放回，保持未跟踪") : a === "delete" ? t("标记删除") : t("写回改动"));
const kept = computed(() => later.value.filter((f) => st.choices[f.path] !== "overwrite"));
const dropNote = computed(() => {
  if (!st.drop) return t("贮藏保持原样，之后还能再取回。");
  if (kept.value.length) {
    const k = kept.value;
    return k.length === 1
      ? t("{name} 没有取回，会留在这条贮藏里；取回的 {taken} 个文件从贮藏里去掉。", { name: fileNameOf(k[0].path), taken: n.value })
      : t("{n} 个文件 没有取回，会留在这条贮藏里；取回的 {taken} 个文件从贮藏里去掉。", { n: k.length, taken: n.value });
  }
  return t("全部取回后，这条贮藏会被删除。");
});
const group = computed(() => d.value.groups[0] ?? null);
const cardText = (f: (typeof later.value)[number]) =>
  f.collide_reason === "base_changed"
    ? t("贮藏之后这个文件在服务器上也改过，用贮藏覆盖会丢掉这些新改动。")
    : f.current_stats
      ? t("贮藏之后，{time} 又改过，现在相对基准 ", { time: f.changed_at ? hm(f.changed_at) : "" })
      : t("贮藏之后，{time} 又改过", { time: f.changed_at ? hm(f.changed_at) : "" });
onMounted(async () => {
  await nextTick();
  root.value?.querySelector<HTMLElement>(later.value.length ? ".rf .seg button.on" : ".tm-primary")?.focus();
});
</script>

<template>
  <div ref="root" class="tm-step">
    <div class="tm-h step">
      <Btn variant="ghost" size="sm" icon :title="t('返回')" :disabled="st.busy !== ''" @click="st.back()"><svg viewBox="0 0 24 24" class="ic" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7" /><path d="M19 12H5" /></svg></Btn>
      <div class="tm-ht">
        <h3 class="trunc">{{ t('取回「{name}」', { name: d.name }) }}</h3>
        <div class="tm-hs trunc">{{ t('{n} 贮藏，{files_count} 个文件', { n: whenLabel(d.created_at), files_count: d.files_count }) }}</div>
      </div>
      <span class="tm-sp" />
      <Btn variant="ghost" size="sm" icon :title="t('关闭')" :disabled="st.busy !== ''" @click="tm.close()"><svg viewBox="0 0 24 24" class="ic" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg></Btn>
    </div>
    <div class="tm-scroll tm-pad">
      <template v-if="later.length">
        <div class="tm-day">{{ t('需要你决定（{n}）', { n: later.length }) }}</div>
        <div v-for="f in later" :key="f.path" :class="['rf', { focus: st.pvFile === f.path }]" @click="st.focusCollide(f.path)">
          <div class="t">
            <span :class="['badge', statusBadge(f)[0]]">{{ statusBadge(f)[1] }}</span>
            <span class="trunc">{{ fileNameOf(f.path) }}</span>
            <span class="tag mod sm tm-ml"><Clock class="ic" />{{ f.collide_reason === "base_changed" ? t("服务器上改过") : t("现在也有改动") }}</span>
          </div>
          <p>
            {{ cardText(f) }}<template v-if="f.collide_reason !== 'base_changed'"><template v-if="f.current_stats"><span class="a-c">+{{ f.current_stats.added }}</span> <span class="d-c">−{{ f.current_stats.removed }}</span></template>{{ t('。左边是两边的差异。') }}</template>
          </p>
          <div class="rf-row">
            {{ t('处理方式') }}
            <Seg :options="options" :model-value="st.choices[f.path] ?? 'keep'" @update:model-value="st.choices[f.path] = $event" />
          </div>
          <SnapNote v-if="st.choices[f.path] === 'overwrite'" class="rf-note">{{ t('覆盖前会把当前内容另存为一条快照，可以在时光机里找回。') }}</SnapNote>
          <SnapNote v-else kind="plain" class="rf-note">{{ t('保留当前时，这个文件不取回，当前内容不动。') }}</SnapNote>
        </div>
      </template>
      <div class="tm-day">{{ later.length ? t("可以直接写回（{n}）", { n: direct.length }) : t("将取回 {n} 个文件", { n: direct.length }) }}</div>
      <div v-for="f in direct" :key="f.path" class="rfl" :title="f.path">
        <span :class="['badge', statusBadge(f)[0]]">{{ statusBadge(f)[1] }}</span>
        <span class="trunc">{{ fileNameOf(f.path) }}</span>
        <span class="act">{{ action(f.restore_action) }}</span>
      </div>
      <div class="tm-notes">
        <div class="chk-row"><Checkbox v-model="st.drop">{{ t('取回后删除这条贮藏') }}</Checkbox></div>
        <SnapNote kind="plain" icon="info">{{ dropNote }}</SnapNote>
        <SnapNote v-if="group" kind="plain" icon="info">{{ t('取回的文件会回到分组「{group}」。', { group }) }}</SnapNote>
      </div>
    </div>
    <div class="tm-f">
      <Btn variant="out" size="sm" :disabled="st.busy !== ''" @click="st.back()">{{ t('返回') }}</Btn>
      <Btn class="tm-primary" variant="primary" size="sm" :loading="st.busy === 'apply'" :disabled="n === 0 && st.busy === ''" @click="st.runApply()">{{ st.busy === "apply" ? t("正在取回…") : t("取回 {n} 个文件", { n }) }}</Btn>
    </div>
  </div>
</template>
