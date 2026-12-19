<script setup lang="ts">
import { Clock, FileWarning, RefreshCw } from "lucide-vue-next";
import { computed } from "vue";
import { useTmStore } from "../../stores/timemachine";
import { trashName } from "../../utils/conflict";
import DiffView from "../diff/DiffView.vue";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import { formatSize } from "../../utils/format";
import { hm, verbOf, whenLabel } from "./tmUtil";
import "../../styles/diff.css";

/**
 * 主画布的预览（过去时，redesign-full 4.4）：上 150 高的当前文件小列表 + 预览条 + 差异。
 * 右列永远是快照；「当时改动」左列是基准，「对比当前」左列是当前工作副本。后来改过的文件在确认步骤里用琥珀条对照。
 */
const props = defineProps<{
  items: { path: string; name: string; dir: string; cls: string; ch: string }[];
  mode: "split" | "inline";
  baseLabel: string;
}>();
const emit = defineEmits<{ pick: [path: string] }>();
const tm = useTmStore();

const snap = computed(() => tm.pvSnap!);
const entry = computed(() => tm.pvEntry);
const when = computed(() => `${whenLabel(snap.value.created_at)} ${verbOf(snap.value)}前`);
const tag = computed(() => `快照（${hm(snap.value.created_at)} ${verbOf(snap.value)}前）`);
const collide = computed(() => tm.step === "confirm" && !!entry.value?.changed_later);
const fileName = computed(() => (tm.pvFile ?? "").split("/").pop() ?? "");
const noBase = computed(() => entry.value?.status_before === "unversioned" || entry.value?.status_before === "added");
const notOnDisk = computed(() => entry.value?.status_before === "unversioned" && !entry.value.exists_now);
const unsaved = computed(() => !!entry.value && !entry.value.stored);
const nowMode = computed(() => tm.pvMode === "current");
const leftLabel = computed(() => (nowMode.value ? "当前工作副本" : props.baseLabel));
const segOptions = computed(() => (noBase.value ? [{ value: "then" as const, label: "当时内容" }] : [{ value: "then" as const, label: "当时改动" }, { value: "current" as const, label: "对比当前" }]));
const same = computed(() => nowMode.value && !!tm.pv.diff && tm.pv.diff.hunks.length === 0);
const inline = computed(() => props.mode === "inline");
const overwrite = computed(() => !!tm.pvFile && tm.choices[tm.pvFile] === "overwrite");
</script>

<template>
  <section class="paper tm-pv">
    <div class="tm-mini" role="listbox" aria-label="当前改动的文件">
      <div v-for="i in items" :key="i.path" class="ws-row" role="option" :title="i.path" @click="emit('pick', i.path)">
        <span :class="['badge', i.cls]">{{ i.ch }}</span>
        <span class="nm trunc">{{ i.name }}</span>
        <span class="dir trunc">{{ "\u200E" + i.dir + "\u200E" }}</span>
      </div>
      <div v-if="!items.length" class="tm-mini-none">工作副本里现在没有未提交的改动</div>
    </div>

    <div v-if="collide" class="pv-bar warn">
      <span class="pv-i"><Clock class="ic" /></span>
      <span class="k1">{{ inline ? `${fileName}：当前内容与快照` : `${fileName} 后来又改过：当前内容与 ${hm(snap.created_at)} 快照对照` }}</span>
    </div>
    <div v-else class="pv-bar">
      <span class="k1">快照预览</span>
      <span class="mono trunc pv-name">{{ fileName }}</span>
      <span class="pv-when">{{ when }}</span>
      <span v-if="notOnDisk" class="tag neu">当前不在磁盘上</span>
      <span class="tm-sp" />
      <Seg v-if="!unsaved" :options="segOptions" :model-value="tm.pvMode" @update:model-value="tm.setMode($event)" />
      <Btn variant="out" size="sm" @click="tm.exitPreview()">退出预览</Btn>
    </div>

    <div v-if="unsaved" class="dp-ph warn tm-ph">
      <FileWarning class="ic i" />
      <h4>这个文件没有存快照</h4>
      <p>{{ verbOf(snap) }}时它有 {{ formatSize(entry!.size) }}，超过单个文件 50 MB 的上限，所以快照里只记了文件名和大小。{{ snap.kind === "delete_unversioned" ? `删除时它移到了${trashName()}，可以从${trashName()}找回。` : snap.kind === "conflict" || snap.kind === "tree_conflict" ? `你的版本移到了${trashName()}，可以从${trashName()}找回。` : "" }}</p>
      <div class="tm-kv"><span>{{ verbOf(snap) }}前 <b class="mono">{{ tm.pvFile }}</b></span><span>大小 <b class="mono">{{ formatSize(entry!.size) }}</b></span></div>
    </div>
    <div v-else-if="tm.pv.error" class="dp-ph tm-ph">
      <h4>读取快照失败</h4>
      <pre class="state-code selectable">{{ tm.pv.error }}</pre>
      <Btn size="sm" @click="tm.setMode(tm.pvMode)"><RefreshCw class="ic sm" />重试</Btn>
    </div>
    <div v-else-if="tm.pv.loading && !tm.pv.diff" class="dpanel"><div class="dv skeleton"><div v-for="i in 8" :key="i" class="sk-line"><Skeleton shape="line" class="soft sk-ln" /><Skeleton :w="`${[68, 82, 54, 76, 42, 88, 61, 49][i - 1]}%`" /></div></div></div>
    <div v-else-if="tm.pv.diff?.binary" class="dp-ph tm-ph"><h4>二进制文件，无法显示差异</h4><p v-if="entry">快照里的大小 {{ formatSize(entry.size) }}</p></div>
    <div v-else-if="tm.pv.diff && tm.pv.diff.too_large != null" class="dp-ph warn tm-ph">
      <FileWarning class="ic i" />
      <h4>文件过大（{{ formatSize(tm.pv.diff.too_large) }}），点击仍要显示</h4>
      <p>直接渲染大文件差异可能导致短暂卡顿，已暂停自动加载。</p>
    </div>
    <div v-else-if="tm.pv.diff" :class="['dpanel', 'tm-body', { pending: tm.pv.loading }]">
      <div v-if="inline && !noBase" class="legend"><span class="lg-d">{{ leftLabel }}</span><span class="lg-a">{{ tag }}</span></div>
      <div v-if="same" class="hunk tm-same">当前工作副本已经是这个样子，没有差异</div>
      <div v-if="collide && !inline" class="tm-cols">
        <div>{{ "当前内容" }}<span :class="['tag', overwrite ? 'mod' : 'neu', 'tm-ml']">{{ overwrite ? "覆盖后另存快照" : "保留" }}</span></div>
        <div class="snapcol">{{ tag }}<span :class="['tag', overwrite ? 'pri' : 'neu', 'tm-ml']">{{ overwrite ? "将写回" : "不写回" }}</span></div>
      </div>
      <DiffView v-if="tm.pv.diff.hunks.length" :diff="tm.pv.diff" :mode="noBase ? 'inline' : mode" :base-label="leftLabel" :work-label="tag" :compact="collide && !inline" />
    </div>
  </section>
</template>
