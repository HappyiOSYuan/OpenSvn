<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, listText } from "../../i18n";
import { CircleAlert, Eye, File as FileIcon, FileQuestionMark, FileWarning, FileX, Folder, GitMerge, Info, RefreshCw, Space } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { runWithAuth } from "../../api/runWithAuth";
import { svnCompareFile, svnDiff, toCommandError } from "../../api/svn";
import type { CommandError, CompareSide, DiffFile } from "../../api/types";
import { useDpStore } from "../../stores/diffplus";
import { useSettingsStore } from "../../stores/settings";
import { isImageName, isSvgName } from "../../utils/extras";
import ImageCompare from "../image/ImageCompare.vue";
import type { ImageSource } from "../../api/types";
import { formatSize } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import DiffSkeleton from "./DiffSkeleton.vue";
import DiffView from "./DiffView.vue";
import { eolSummary, type DiffLocate } from "./rows";
import "../../styles/diff.css";
import "../../styles/diffplus.css";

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
  /** A modified text file of the working copy: each place gets "还原这一处". */
  hunk?: boolean;
  /** The revision the working copy diff starts from (BASE), for the button's hint and the time machine note. */
  baseRev?: number | null;
}>();
const emit = defineEmits<{ loaded: [diff: DiffFile | null]; resolve: [] }>();

const ACTION_LABEL = { get added() { return t("新增"); }, get modified() { return t("修改", { ctx: "status" }); }, get deleted() { return t("删除", { ctx: "status" }); } } as const;
const ACTION_CLASS = { added: "add", modified: "mod", deleted: "del" } as const;

const settings = useSettingsStore();
const dp = useDpStore();
const opts = computed(() => settings.diffOptions);
const optsOn = computed(() => opts.value.ignore_space || opts.value.ignore_eol);
/** Lines of the shown diff whose change was only whitespace (new-file line numbers). */
const ignored = ref<Set<number> | null>(null);
const reflow = ref(0);
const leaving = ref(-1);
const diff = ref<DiffFile | null>(null);
const error = ref<CommandError | null>(null);
const loading = ref(false);
const cache = new Map<string, DiffFile>();
let token = 0;
let lastStamp = props.stamp;

/** A picture: the image comparison takes the place of the text diff (an SVG can switch back to its source). */
const svgSrc = ref(false);
const imgShow = computed(() => isImageName(props.file) && !props.conflict && !props.missing);
const imgText = computed(() => imgShow.value && isSvgName(props.file) && svgSrc.value);
const imgSides = computed<{ left: ImageSource; right: ImageSource; ll: string; rl: string }>(() => {
  const url = (rev: number | null) => (props.baseUrl ? { url: `${props.baseUrl.replace(/\/+$/, "")}/${props.file}`, rev } : null);
  if (props.compare) {
    const { a, b } = props.compare;
    return { left: a, right: b, ll: `r${a}`, rl: b === "WORKING" ? t("工作副本") : `r${b}` };
  }
  if (props.revision != null) {
    const r = props.revision;
    return { left: url(r - 1) ?? r - 1, right: url(r) ?? r, ll: `r${r - 1}`, rl: `r${r}` };
  }
  return { left: "BASE", right: "WORKING", ll: props.baseRev != null ? `r${props.baseRev}` : t("基础版本"), rl: props.untracked ? t("工作副本（新增）") : t("工作副本") };
});
const imgAbs = computed(() => (props.path ? `${props.path.replace(/[/\\]+$/, "")}/${props.file}` : ""));
watch(svgSrc, () => void load());
watch(() => props.file, () => (svgSrc.value = false));

async function load(force = false) {
  const o = optsOn.value ? { ...opts.value } : undefined;
  const key = `${props.path}\0${props.file}\0${props.revision ?? ""}\0${props.baseUrl ?? ""}\0${props.compare ? `${props.compare.a}:${props.compare.b}` : ""}\0${force ? 1 : 0}\0${o ? `${+o.ignore_space}${+o.ignore_eol}` : ""}`;
  const seq = ++token;
  error.value = null;
  if (props.untracked || props.missing || props.conflict || (imgShow.value && !imgText.value)) {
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
    const d = await runWithAuth((c) => (cmp ? svnCompareFile(props.path, props.file, cmp.a, cmp.b, c, o) : svnDiff(props.path, props.file, props.revision, force, props.baseUrl, c, o)));
    if (seq !== token) return;
    cache.set(key, d);
    diff.value = d;
    ignored.value = null;
    emit("loaded", d);
    if (o && (d.hidden_lines ?? 0) > 0 && !d.whitespace_only) void loadIgnored(d, seq);
  } catch (e) {
    if (seq !== token) return;
    diff.value = null;
    error.value = toCommandError(e);
    emit("loaded", null);
  } finally {
    if (seq === token) loading.value = false;
  }
}

/** The plain diff next to the shown one: lines that are only context in the shown diff but were changes in it. */
async function loadIgnored(d: DiffFile, seq: number) {
  try {
    const cmp = props.compare;
    const plain = await runWithAuth((c) => (cmp ? svnCompareFile(props.path, props.file, cmp.a, cmp.b, c) : svnDiff(props.path, props.file, props.revision, false, props.baseUrl, c)));
    if (seq !== token) return;
    const adds = new Set<number>();
    for (const h of plain.hunks) for (const l of h.lines) if (l.kind === "add" && l.new_no != null) adds.add(l.new_no);
    const out = new Set<number>();
    for (const h of d.hunks) for (const l of h.lines) if (l.kind === "ctx" && l.new_no != null && adds.has(l.new_no)) out.add(l.new_no);
    ignored.value = out;
  } catch {
    ignored.value = null;
  }
}

watch(
  () => [props.path, props.file, props.revision, props.baseUrl, props.untracked, props.missing, !!props.conflict, props.compare?.a, props.compare?.b],
  () => void load(),
  { immediate: true },
);
watch(
  () => [opts.value.ignore_space, opts.value.ignore_eol],
  () => {
    reflow.value++;
    void load();
  },
);

// ---- the notes above the code ----
const stripText = computed(() => {
  const n = diff.value?.hidden_lines ?? 0;
  if (!optsOn.value || n <= 0 || diff.value?.whitespace_only) return null;
  const { ignore_space: sp, ignore_eol: eol } = opts.value;
  if (sp && eol) return { head: t("已忽略空白和换行符差异："), n, tail: t("只改了空白或换行符，没有显示。提交时仍会带上。") };
  if (sp) return { head: t("已忽略空白差异："), n, tail: t("只改了缩进或行尾空格，没有显示。提交时仍会带上。") };
  return { head: t("已忽略换行符差异：另外 "), n, tail: t("只改了换行符，没有显示。提交时仍会带上。") };
});
function showAll() {
  void settings.setDiffOptions({ ignore_space: false, ignore_eol: false });
}
const eol = computed(() => (diff.value && !optsOn.value && diff.value.eol_mostly ? eolSummary(diff.value) : null));
const eolWay = computed(() => (eol.value?.from === "CRLF" ? t("CRLF 变成了 LF") : eol.value?.from === "LF" ? t("LF 变成了 CRLF") : t("换行符变了")));

// ---- 还原这一处 ----
const revertProp = computed(() => {
  if (!props.hunk || !diff.value?.fingerprint || !diff.value.changes?.length) return null;
  return {
    rev: props.baseRev != null ? `r${props.baseRev}` : t("基准版本"),
    why: optsOn.value ? t("忽略空白时显示的不是文件真实的样子，不能按处还原。先在「差异选项」里关掉。") : undefined,
  };
});
async function onRevert(g: number) {
  const d = diff.value;
  const place = d?.changes?.[g];
  if (!d || !place || !d.fingerprint || dp.reverting) return;
  leaving.value = g;
  const wait = new Promise((r) => window.setTimeout(r, document.documentElement.classList.contains("rm") ? 120 : 240));
  const ok = dp.revertHunk(props.path, props.file, place, d.fingerprint, { rev: props.baseRev ?? null, last: (d.changes?.length ?? 0) === 1 });
  await Promise.all([wait, ok]);
  leaving.value = -1;
}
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
    <ImageCompare
      v-if="imgShow"
      :key="`${file}|${revision ?? ''}|${compare ? `${compare.a}:${compare.b}` : ''}`"
      v-model:src="svgSrc"
      :path="path"
      :target="file"
      :name="file.slice(file.lastIndexOf('/') + 1)"
      :left="imgSides.left"
      :right="imgSides.right"
      :left-label="imgSides.ll"
      :right-label="imgSides.rl"
      :svg="isSvgName(file)"
      :open-abs="revision == null && !compare ? imgAbs : ''"
    >
      <template #source>
        <DiffSkeleton v-if="loading && !diff" :mode="mode" :compact="compact" :rows="compact ? 8 : 18" />
        <div v-else-if="diff && diff.hunks.length" class="dp-wrap"><DiffView :diff="diff" :mode="mode" :compact="compact" :base-label="baseLabel" :invisible="settings.showInvisible" :ignored="ignored" :leaving="leaving" /></div>
        <div v-else class="dp-ph"><p>{{ error ? error.message : t("文本没有差异") }}</p></div>
      </template>
    </ImageCompare>
    <div v-else-if="conflict" class="dp-card red">
      <div class="dp-ic"><GitMerge class="ic" /></div>
      <div class="dp-t">
        <h4>{{ conflict.title }}</h4>
        <p>{{ conflict.desc ?? t("更新时，服务器的改动和你的本地改动落在同一处。先解决冲突，这个文件才能提交。") }}</p>
        <Btn variant="primary" size="sm" @click="emit('resolve')">{{ t('去解决') }}</Btn>
      </div>
    </div>
    <div v-else-if="missing" class="dp-card">
      <div class="dp-ic"><FileX class="ic" /></div>
      <div class="dp-t">
        <h4>{{ t('磁盘上没有这个文件') }}</h4>
        <p>{{ t('svn 还记着它，但它被移走或删掉了。还原会从基础版本取回；要从版本库删掉它，用提交里的「缺失」分组。') }}</p>
      </div>
    </div>
    <div v-else-if="untracked" class="dp-card">
      <div class="dp-ic"><FileQuestionMark class="ic" /></div>
      <div class="dp-t">
        <h4>{{ t('未跟踪的文件') }}</h4>
        <p>{{ t('加入后才会出现在提交里。') }}</p>
      </div>
    </div>
    <div v-else-if="error" class="dp-ph">
      <CircleAlert v-if="error.kind !== 'binary'" class="ic i err" /><FileIcon v-else class="ic i" />
      <h4>{{ error.kind === "binary" ? t("二进制文件，无法显示差异") : t("读取差异失败") }}</h4>
      <pre v-if="error.kind !== 'binary'" class="state-code selectable">{{ error.message }}</pre>
      <Btn v-if="error.kind !== 'binary'" size="sm" @click="load()"><RefreshCw class="ic sm" />{{ t('重试') }}</Btn>
    </div>
    <DiffSkeleton v-else-if="loading && !diff" :mode="mode" :compact="compact" :rows="compact ? 8 : 18" />
    <div v-else-if="diff?.binary" class="dp-ph">
      <FileIcon class="ic i" />
      <h4>{{ t('二进制文件，无法显示差异') }}</h4>
      <div v-if="revision != null ? diff.size != null || diff.base_size != null : diff.size != null" class="kvs">
        <template v-if="revision != null">
          <span v-if="diff.base_size != null">{{ t('r{rev} 之前：', { rev: revision - 1 }) }}<b class="mono">{{ formatSize(diff.base_size) }}</b></span>
          <span v-if="diff.size != null">{{ t('r{rev}：', { rev: revision }) }}<b class="mono">{{ formatSize(diff.size) }}</b></span>
        </template>
        <span v-else>{{ t('工作副本：') }}<b class="mono">{{ formatSize(diff.size!) }}</b></span>
      </div>
    </div>
    <div v-else-if="diff?.too_large != null" class="dp-ph warn">
      <FileWarning class="ic i" />
      <h4>{{ t('文件过大（{n}），点击仍要显示', { n: formatSize(diff.too_large) }) }}</h4>
      <p>{{ t('直接渲染大文件差异可能导致短暂卡顿，已暂停自动加载。') }}</p>
      <Btn size="sm" :loading="loading" @click="load(true)"><Eye v-if="!loading" class="ic sm" />{{ t('仍要显示') }}</Btn>
    </div>
    <div v-else-if="diff?.whitespace_only && diff.hunks.length === 0 && !diff.props.length" class="dp-ph dpw-only">
      <Space class="ic i" />
      <h4>{{ t('忽略空白后没有差异') }}</h4>
      <p>{{ t('这个文件只改了空白：行尾空格和缩进。提交时这些改动仍会带上，不想要就还原这个文件。') }}</p>
      <Btn size="sm" @click="showAll">{{ t('显示空白差异') }}</Btn>
    </div>
    <div v-else-if="diff && diff.hunks.length === 0 && !diff.props.length" class="dp-ph">
      <FileIcon class="ic i" />
      <h4>{{ t('没有可显示的文本差异') }}</h4>
      <p>{{ t('这个文件的内容没有变化，可能只改了属性。') }}</p>
    </div>
    <template v-else-if="diff">
      <section v-if="diff.props.length" :class="['dp-prop', { solo: diff.hunks.length === 0 }]" :aria-label="t('属性改动')">
        <div class="pr-h">
          <Folder v-if="diff.path === '.' || diff.path === ''" class="ic sm" /><FileIcon v-else class="ic sm" />
          <span class="pr-p mono selectable trunc">{{ diff.path === "." ? file : diff.path || file }}</span>
          <span class="pr-n mono trunc">{{ listText(diff.props.map((p) => p.name)) }}</span>
        </div>
        <div v-for="p in diff.props" :key="p.name" class="pr-i">
          <div class="pr-hd">
            <span class="pc-name mono selectable">{{ p.name }}</span>
            <span :class="['ptag', ACTION_CLASS[p.action]]">{{ ACTION_LABEL[p.action] }}</span>
          </div>
          <pre v-if="p.old != null" class="pc-val del mono selectable">{{ p.old }}</pre>
          <pre v-if="p.new != null" class="pc-val add mono selectable">{{ p.new }}</pre>
        </div>
        <div v-if="diff.hunks.length === 0" class="pr-f">{{ file === "." ? t("只有属性改动，目录里的文件没有变化") : t("只有属性改动，文件内容没有变化") }}</div>
      </section>
      <div v-if="stripText" class="dp-strip" role="status">
        <Info class="ic sm" /><span class="dp-st">{{ stripText.head }}<b>{{ t('{n} 行', { n: stripText.n }) }}</b>{{ stripText.tail }}</span>
        <button type="button" class="dp-sb" @click="showAll">{{ t('显示') }}</button>
      </div>
      <div v-if="eol" class="dp-eol" role="status">
        <Info class="ic" />
        <div>
          <p class="eh"><template v-if="eol.real > 0"><b>{{ t('{pairs} 行都只是换行符变了（{eolWay}），内容真正改了的只有 {real} 行。', { pairs: eol.pairs, eolWay, real: eol.real }) }}</b></template><template v-else><b>{{ t('这个文件每一行都只改了换行符（{eolWay}），内容没有变化。', { eolWay }) }}</b></template></p>
          <p class="es"><T k="多半是编辑器换了换行设置。想保持 CRLF，在编辑器里改回去，或者给这个文件设 {prop}。"><template #prop><span class="mono">svn:eol-style</span></template></T></p>
        </div>
        <Btn size="sm" @click="settings.setDiffOptions({ ignore_eol: true })">{{ t('忽略换行符差异') }}</Btn>
      </div>
      <div v-if="diff.hunks.length" :key="reflow" :class="['dp-wrap', { rf: reflow > 0 }]">
        <DiffView :diff="diff" :mode="mode" :compact="compact" :base-label="baseLabel" :locate="locate" :invisible="settings.showInvisible" :ignored="ignored" :revert="revertProp" :leaving="leaving" @revert="onRevert" />
      </div>
    </template>
  </div>
</template>
