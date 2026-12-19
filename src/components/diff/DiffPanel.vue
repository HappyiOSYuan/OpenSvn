<script setup lang="ts">
import { CircleAlert, Eye, File as FileIcon, FileWarning, RefreshCw } from "lucide-vue-next";
import { ref, watch } from "vue";
import { svnDiff, toCommandError } from "../../api/svn";
import type { CommandError, DiffFile } from "../../api/types";
import { formatSize } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import DiffView from "./DiffView.vue";
import type { DiffLocate } from "./rows";

const props = defineProps<{
  /** Working copy path. */
  path: string;
  /** File path relative to it. */
  file: string;
  /** With a revision: that revision's change (svn diff -c). */
  revision?: number | null;
  mode: "split" | "inline";
  compact?: boolean;
  /** Changing this reloads the diff (after a refresh, update, revert...). */
  stamp?: number;
  /** Untracked files have nothing to compare. */
  untracked?: boolean;
  baseLabel?: string;
  /** Scroll to this line of the new file and mark it (pre-commit "查看位置"). */
  locate?: DiffLocate | null;
}>();
const emit = defineEmits<{ loaded: [diff: DiffFile | null] }>();

const ACTION_LABEL = { added: "新增", modified: "修改", deleted: "删除" } as const;
const ACTION_CLASS = { added: "st-added", modified: "st-modified", deleted: "st-deleted" } as const;

const diff = ref<DiffFile | null>(null);
const error = ref<CommandError | null>(null);
const loading = ref(false);
const cache = new Map<string, DiffFile>();
let token = 0;
let lastStamp = props.stamp;

async function load(force = false) {
  const key = `${props.path}\0${props.file}\0${props.revision ?? ""}\0${force ? 1 : 0}`;
  const seq = ++token;
  error.value = null;
  if (props.untracked) {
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
    const d = await svnDiff(props.path, props.file, props.revision, force);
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
  () => [props.path, props.file, props.revision, props.untracked],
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
    <div v-if="untracked" class="state-box compact">
      <div class="state-ic"><FileIcon class="ic lg" /></div>
      <div class="state-title">未加入版本控制</div>
      <p class="state-desc">这个文件还没有被 svn 跟踪，没有可比较的差异。</p>
    </div>
    <div v-else-if="error" class="state-box compact">
      <div class="state-ic err"><CircleAlert class="ic lg tint-red" /></div>
      <div class="state-title">{{ error.kind === "binary" ? "二进制文件，无法显示差异" : "读取差异失败" }}</div>
      <pre v-if="error.kind !== 'binary'" class="state-code selectable">{{ error.message }}</pre>
      <div v-if="error.kind !== 'binary'" class="state-acts"><Btn @click="load()"><RefreshCw class="ic sm" />重试</Btn></div>
    </div>
    <div v-else-if="loading && !diff" class="dv skeleton" :class="mode">
      <div v-for="i in compact ? 6 : 12" :key="i" class="sk-line">
        <Skeleton shape="line" class="soft sk-ln" /><Skeleton :w="`${[68, 82, 54, 76, 42, 88, 61, 49, 72, 36, 58, 80][i % 12]}%`" :class="i % 2 ? 'soft' : ''" />
      </div>
    </div>
    <div v-else-if="diff?.binary" class="state-box compact">
      <div class="state-ic"><FileIcon class="ic lg" /></div>
      <div class="state-title">二进制文件，无法显示差异</div>
    </div>
    <div v-else-if="diff?.too_large != null" class="state-box compact">
      <div class="state-ic warn"><FileWarning class="ic lg tint-amber" /></div>
      <div class="state-title">文件过大（{{ formatSize(diff.too_large) }}），点击仍要显示</div>
      <p class="state-desc">直接渲染大文件差异可能导致短暂卡顿，已暂停自动加载。</p>
      <div class="state-acts"><Btn :loading="loading" @click="load(true)"><Eye v-if="!loading" class="ic sm" />仍要显示</Btn></div>
    </div>
    <div v-else-if="diff && diff.hunks.length === 0 && !diff.props.length" class="state-box compact">
      <div class="state-ic"><FileIcon class="ic lg" /></div>
      <div class="state-title">没有可显示的文本差异</div>
      <p class="state-desc">这个文件的内容没有变化，可能只改了属性。</p>
    </div>
    <template v-else-if="diff">
      <section v-if="diff.props.length" :class="['pchanges', { solo: diff.hunks.length === 0 }]" aria-label="属性改动">
        <div class="pc-title">属性改动</div>
        <div v-for="p in diff.props" :key="p.name" class="pc-item">
          <div class="pc-head">
            <span class="pc-name mono selectable">{{ p.name }}</span>
            <span :class="['ptag', ACTION_CLASS[p.action]]">{{ ACTION_LABEL[p.action] }}</span>
          </div>
          <pre v-if="p.old != null" class="pc-val del mono selectable">{{ p.old }}</pre>
          <pre v-if="p.new != null" class="pc-val add mono selectable">{{ p.new }}</pre>
        </div>
      </section>
      <DiffView v-if="diff.hunks.length" :diff="diff" :mode="mode" :compact="compact" :base-label="baseLabel" :locate="locate" />
    </template>
  </div>
</template>
