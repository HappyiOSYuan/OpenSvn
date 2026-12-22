<script setup lang="ts">
import { t } from "../../i18n";
import { Clock, FileWarning, RefreshCw } from "lucide-vue-next";
import { computed } from "vue";
import { useStashStore } from "../../stores/stash";
import { formatSize } from "../../utils/format";
import DiffView from "../diff/DiffView.vue";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import DiffSkeleton from "../diff/DiffSkeleton.vue";
import { hm, whenLabel } from "../timemachine/tmUtil";
import "../../styles/diff.css";

/** 主画布的贮藏预览（handoff 2.4）：和时光机预览同一个版式，但不褪色（贮藏不是过去时）。 */
defineProps<{
  items: { path: string; name: string; dir: string; cls: string; ch: string }[];
  mode: "split" | "inline";
}>();
const emit = defineEmits<{ pick: [path: string] }>();
const st = useStashStore();
const s = computed(() => st.current!);
const entry = computed(() => st.pvEntry);
const fileName = computed(() => (st.pvFile ?? "").split("/").pop() ?? "");
const collide = computed(() => st.step === "confirm" && !!entry.value?.collides);
const nowMode = computed(() => st.pvMode === "current");
const noBase = computed(() => entry.value?.restore_action === "write_add" || entry.value?.restore_action === "write_untracked");
const oneCol = computed(() => noBase.value && !nowMode.value);
const leftLabel = computed(() => (nowMode.value ? t("当前工作副本") : t("基准 r{base_rev}", { base_rev: s.value.base_rev })));
const rightLabel = computed(() => (noBase.value && !nowMode.value ? (entry.value?.restore_action === "write_add" ? t("新增文件的内容") : t("未跟踪文件的内容")) : t("贮藏的改动")));
const tag = computed(() => t("贮藏内容（{n}）", { n: hm(s.value.created_at) }));
const curTag = computed(() => (entry.value?.changed_at ? t("当前内容（{time}）", { time: hm(entry.value.changed_at) }) : t("当前内容")));
const segOptions = computed(() => (noBase.value ? [{ value: "then" as const, label: t("贮藏内容") }] : [{ value: "then" as const, label: t("贮藏的改动") }, { value: "current" as const, label: t("对比当前") }]));
const same = computed(() => nowMode.value && !!st.pv.diff && st.pv.diff.hunks.length === 0);
const overwrite = computed(() => !!st.pvFile && st.choices[st.pvFile] === "overwrite");
function setMode(m: "then" | "current") {
  st.pvMode = m;
  st.reloadPreview();
}
</script>

<template>
  <section class="paper tm-pv stash-pv">
    <div class="tm-mini" role="listbox" :aria-label="t('当前改动的文件')">
      <div v-for="i in items" :key="i.path" class="ws-row" role="option" :title="i.path" @click="emit('pick', i.path)">
        <span :class="['badge', i.cls]">{{ i.ch }}</span>
        <span class="nm trunc">{{ i.name }}</span>
        <span class="dir trunc">{{ "\u200E" + i.dir + "\u200E" }}</span>
      </div>
      <div v-if="!items.length" class="tm-mini-none">{{ t('工作副本里现在没有未提交的改动') }}</div>
    </div>

    <div v-if="collide" class="pv-bar warn">
      <span class="pv-i"><Clock class="ic" /></span>
      <span class="k1">{{ t('{fileName} 贮藏后又改过：当前内容与贮藏对照', { fileName }) }}</span>
    </div>
    <div v-else class="pv-bar">
      <span class="k1">{{ t('贮藏预览') }}</span>
      <span class="mono trunc pv-name">{{ fileName }}</span>
      <span class="pv-when">{{ t('「{name}」{n}', { name: s.name, n: whenLabel(s.created_at) }) }}</span>
      <span class="tm-sp" />
      <Seg :options="segOptions" :model-value="st.pvMode" @update:model-value="setMode" />
      <Btn variant="out" size="sm" @click="st.exitPreview()">{{ t('退出预览') }}</Btn>
    </div>

    <div v-if="st.pv.error" class="dp-ph tm-ph">
      <h4>{{ t('读取贮藏失败') }}</h4>
      <pre class="state-code selectable">{{ st.pv.error }}</pre>
      <Btn size="sm" @click="st.reloadPreview()"><RefreshCw class="ic sm" />{{ t('重试') }}</Btn>
    </div>
    <div v-else-if="st.pv.loading && !st.pv.diff" class="dpanel"><DiffSkeleton :mode="mode" :rows="18" /></div>
    <div v-else-if="st.pv.diff?.binary" class="dp-ph tm-ph"><h4>{{ t('二进制文件，无法显示差异') }}</h4><p v-if="entry">{{ t('贮藏里的大小 {n}', { n: formatSize(entry.size) }) }}</p></div>
    <div v-else-if="st.pv.diff && st.pv.diff.too_large != null" class="dp-ph warn tm-ph">
      <FileWarning class="ic i" />
      <h4>{{ t('文件过大（{n}），暂不显示差异', { n: formatSize(st.pv.diff.too_large) }) }}</h4>
    </div>
    <div v-else-if="st.pv.diff" :class="['dpanel', 'tm-body', { pending: st.pv.loading }]">
      <div v-if="mode === 'inline' || oneCol || collide" class="legend">
        <span class="lg-d">{{ collide ? curTag : leftLabel }}</span><span class="lg-a">{{ collide ? tag : rightLabel }}</span>
      </div>
      <div v-if="same" class="hunk tm-same">{{ t('当前工作副本已经是这个样子，没有差异') }}</div>
      <div v-if="collide && mode !== 'inline'" class="tm-cols">
        <div>{{ curTag }}<span :class="['tag', overwrite ? 'mod' : 'neu', 'tm-ml']">{{ overwrite ? t("覆盖前另存快照") : t("保留") }}</span></div>
        <div class="snapcol">{{ tag }}<span :class="['tag', overwrite ? 'pri' : 'neu', 'tm-ml']">{{ overwrite ? t("将写回") : t("不写回") }}</span></div>
      </div>
      <DiffView v-if="st.pv.diff.hunks.length" :diff="st.pv.diff" :mode="oneCol ? 'inline' : mode" :base-label="collide ? curTag : leftLabel" :work-label="collide ? tag : rightLabel" :compact="collide && mode !== 'inline'" />
    </div>
  </section>
</template>
