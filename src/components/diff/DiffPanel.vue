<script setup lang="ts">
import { CircleAlert, Eye, File as FileIcon, FileQuestionMark, FileWarning, FileX, Folder, GitMerge, RefreshCw } from "lucide-vue-next";
import { ref, watch } from "vue";
import { runWithAuth } from "../../api/runWithAuth";
import { svnCompareFile, svnDiff, toCommandError } from "../../api/svn";
import type { CommandError, CompareSide, DiffFile } from "../../api/types";
import { formatSize } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import DiffSkeleton from "./DiffSkeleton.vue";
import DiffView from "./DiffView.vue";
import type { DiffLocate } from "./rows";
import "../../styles/diff.css";

const props = defineProps<{
  /** Working copy path. */
  path: string;
  /** File path relative to it. */
  file: string;
  /** With a revision: that revision's change (svn diff -c). */
  revision?: number | null;
  /** Compare two versions of `file` (revision A against B, a revision or "WORKING") instead of showing a change. */
  compare?: { a: number; b: CompareSide } | null;
  /** With a revision: `file` lives in this other branch / tag URL, not the working copy. */
  baseUrl?: string | null;
  mode: "split" | "inline";
  compact?: boolean;
  /** Changing this reloads the diff (after a refresh, update, revert...). */
  stamp?: number;
  /** Untracked files have nothing to compare. */
  untracked?: boolean;
  baseLabel?: string;
  /** Scroll to this line of the new file and mark it (pre-commit "查看位置"). */
  locate?: DiffLocate | null;
  /** The file is gone from disk (svn status "missing"): nothing to compare, say so. */
  missing?: boolean;
  /** A conflicted file: the diff is not the place to resolve it; show a card with a way into the conflict view. */
  conflict?: { title: string; desc?: string } | null;
}>();
const emit = defineEmits<{ loaded: [diff: DiffFile | null]; resolve: [] }>();

const ACTION_LABEL = { added: "新增", modified: "修改", deleted: "删除" } as const;
const ACTION_CLASS = { added: "add", modified: "mod", deleted: "del" } as const;

const diff = ref<DiffFile | null>(null);
const error = ref<CommandError | null>(null);
const loading = ref(false);
const cache = new Map<string, DiffFile>();
let token = 0;
let lastStamp = props.stamp;

async function load(force = false) {
  const key = `${props.path}\0${props.file}\0${props.revision ?? ""}\0${props.baseUrl ?? ""}\0${props.compare ? `${props.compare.a}:${props.compare.b}` : ""}\0${force ? 1 : 0}`;
  const seq = ++token;
  error.value = null;
  if (props.untracked || props.missing || props.conflict) {
    diff.value = null;
    loading.value = false;
    emit("loaded", null);
    return;
  }
  const hit = cache.get(key);
  if (hit) {
    diff.value = hit;
    loading.value = false;
    emit("loaded", hit);
    return;
  }
  loading.value = true;
  try {
    const cmp = props.compare;
    const d = await runWithAuth((c) => (cmp ? svnCompareFile(props.path, props.file, cmp.a, cmp.b, c) : svnDiff(props.path, props.file, props.revision, force, props.baseUrl, c)));
    if (seq !== token) return;
    cache.set(key, d);
    diff.value = d;
    emit("loaded", d);
  } catch (e) {
    if (seq !== token) return;
    diff.value = null;
    error.value = toCommandError(e);
    emit("loaded", null);
  } finally {
    if (seq === token) loading.value = false;
  }
}

watch(
  () => [props.path, props.file, props.revision, props.baseUrl, props.untracked, props.missing, !!props.conflict, props.compare?.a, props.compare?.b],
  () => void load(),
  { immediate: true },
);
watch(
  () => props.stamp,
  (s) => {
    if (s === lastStamp) return;
    lastStamp = s;
    cache.clear();
    void load();
  },
);
</script>

<template>
  <div class="dpanel">
    <div v-if="conflict" class="dp-card red">
      <div class="dp-ic"><GitMerge class="ic" /></div>
      <div class="dp-t">
        <h4>{{ conflict.title }}</h4>
        <p>{{ conflict.desc ?? "更新时，服务器的改动和你的本地改动落在同一处。先解决冲突，这个文件才能提交。" }}</p>
        <Btn variant="primary" size="sm" @click="emit('resolve')">去解决</Btn>
      </div>
    </div>
    <div v-else-if="missing" class="dp-card">
      <div class="dp-ic"><FileX class="ic" /></div>
      <div class="dp-t">
        <h4>磁盘上没有这个文件</h4>
        <p>svn 还记着它，但它被移走或删掉了。还原会从基础版本取回；要从版本库删掉它，用提交里的「缺失」分组。</p>
      </div>
    </div>
    <div v-else-if="untracked" class="dp-card">
      <div class="dp-ic"><FileQuestionMark class="ic" /></div>
      <div class="dp-t">
        <h4>未跟踪的文件</h4>
        <p>加入后才会出现在提交里。</p>
      </div>
    </div>
    <div v-else-if="error" class="dp-ph">
      <CircleAlert v-if="error.kind !== 'binary'" class="ic i err" /><FileIcon v-else class="ic i" />
      <h4>{{ error.kind === "binary" ? "二进制文件，无法显示差异" : "读取差异失败" }}</h4>
      <pre v-if="error.kind !== 'binary'" class="state-code selectable">{{ error.message }}</pre>
      <Btn v-if="error.kind !== 'binary'" size="sm" @click="load()"><RefreshCw class="ic sm" />重试</Btn>
    </div>
    <DiffSkeleton v-else-if="loading && !diff" :mode="mode" :compact="compact" :rows="compact ? 8 : 18" />
    <div v-else-if="diff?.binary" class="dp-ph">
      <FileIcon class="ic i" />
      <h4>二进制文件，无法显示差异</h4>
      <div v-if="revision != null ? diff.size != null || diff.base_size != null : diff.size != null" class="kvs">
        <template v-if="revision != null">
          <span v-if="diff.base_size != null">r{{ revision - 1 }} 之前：<b class="mono">{{ formatSize(diff.base_size) }}</b></span>
          <span v-if="diff.size != null">r{{ revision }}：<b class="mono">{{ formatSize(diff.size) }}</b></span>
        </template>
        <span v-else>工作副本：<b class="mono">{{ formatSize(diff.size!) }}</b></span>
      </div>
    </div>
    <div v-else-if="diff?.too_large != null" class="dp-ph warn">
      <FileWarning class="ic i" />
      <h4>文件过大（{{ formatSize(diff.too_large) }}），点击仍要显示</h4>
      <p>直接渲染大文件差异可能导致短暂卡顿，已暂停自动加载。</p>
      <Btn size="sm" :loading="loading" @click="load(true)"><Eye v-if="!loading" class="ic sm" />仍要显示</Btn>
    </div>
    <div v-else-if="diff && diff.hunks.length === 0 && !diff.props.length" class="dp-ph">
      <FileIcon class="ic i" />
      <h4>没有可显示的文本差异</h4>
      <p>这个文件的内容没有变化，可能只改了属性。</p>
    </div>
    <template v-else-if="diff">
      <section v-if="diff.props.length" :class="['dp-prop', { solo: diff.hunks.length === 0 }]" aria-label="属性改动">
        <div class="pr-h">
          <Folder v-if="diff.path === '.' || diff.path === ''" class="ic sm" /><FileIcon v-else class="ic sm" />
          <span class="pr-p mono selectable trunc">{{ diff.path === "." ? file : diff.path || file }}</span>
          <span class="pr-n mono trunc">{{ diff.props.map((p) => p.name).join("、") }}</span>
        </div>
        <div v-for="p in diff.props" :key="p.name" class="pr-i">
          <div class="pr-hd">
            <span class="pc-name mono selectable">{{ p.name }}</span>
            <span :class="['ptag', ACTION_CLASS[p.action]]">{{ ACTION_LABEL[p.action] }}</span>
          </div>
          <pre v-if="p.old != null" class="pc-val del mono selectable">{{ p.old }}</pre>
          <pre v-if="p.new != null" class="pc-val add mono selectable">{{ p.new }}</pre>
        </div>
        <div v-if="diff.hunks.length === 0" class="pr-f">{{ file === "." ? "只有属性改动，目录里的文件没有变化" : "只有属性改动，文件内容没有变化" }}</div>
      </section>
      <DiffView v-if="diff.hunks.length" :diff="diff" :mode="mode" :compact="compact" :base-label="baseLabel" :locate="locate" />
    </template>
  </div>
</template>
