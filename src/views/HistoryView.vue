<script setup lang="ts">
import { ArrowDownToLine, Calendar, CircleAlert, History, RefreshCw, RotateCcw, Search, User, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { runWithAuth } from "../api/runWithAuth";
import { svnBlame, svnIncomingLog, svnLog, svnRevisionFiles, toCommandError } from "../api/svn";
import type { BlameLine, CommandError, DiffFile, RevisionFile, SvnLogEntry } from "../api/types";
import BlameView from "../components/diff/BlameView.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import PageTop from "../components/layout/PageTop.vue";
import Btn from "../components/ui/Btn.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import FileStat from "../components/ui/FileStat.vue";
import MenuButton from "../components/ui/MenuButton.vue";
import SearchField from "../components/ui/SearchField.vue";
import Seg from "../components/ui/Seg.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import StatusBadge from "../components/ui/StatusBadge.vue";
import { openContextMenu } from "../composables/useContextMenu";
import { useNarrow } from "../composables/useNarrow";
import { DEFAULT_DAYS, useHistoryStore } from "../stores/history";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { authorTone, fullDateTime, shortDateTime } from "../utils/format";
import { middleEllipsis, splitPath } from "../utils/wc";

const PAGE = 50;
const route = useRoute();
const router = useRouter();
const ws = useWorkspaceStore();
const wc = useWcStore();
const hs = useHistoryStore();

const path = computed(() => ws.currentPath ?? "");
const incoming = computed(() => route.query.incoming === "1");
/** Only the history of this file or directory (relative to the working copy root); empty = whole working copy. */
const target = computed(() => (!incoming.value && typeof route.query.path === "string" ? route.query.path : ""));
const targetShort = computed(() => middleEllipsis(target.value));
function clearTarget() {
  void router.replace({ name: "history" });
}
const updating = computed(() => wc.updating !== null);
const narrow = useNarrow();
const subText = computed(() => {
  const u = ws.current?.url ?? "";
  return narrow.value ? u.split("/").slice(-2).join("/") : u;
});

// ---- list ----
const entries = ref<SvnLogEntry[]>([]);
const loading = ref(true);
const loadingMore = ref(false);
const hasMore = ref(false);
const error = ref<CommandError | null>(null);
const authors = ref<string[]>([]);
const listEl = ref<HTMLElement | null>(null);
let listToken = 0;
/** A revision opened from a blame block that is not in the loaded pages. */
const pinned = ref<SvnLogEntry | null>(null);

function rememberAuthors(list: SvnLogEntry[]) {
  const set = new Set(authors.value);
  for (const e of list) if (e.author) set.add(e.author);
  authors.value = [...set].sort((a, b) => a.localeCompare(b, "zh-CN"));
}

async function loadFirst() {
  const seq = ++listToken;
  loading.value = true;
  loadingMore.value = false;
  error.value = null;
  try {
    const list = incoming.value
      ? await runWithAuth((c) => svnIncomingLog(path.value, target.value || null, c))
      : await runWithAuth((c) =>
          svnLog(
            path.value,
            { limit: PAGE, search: hs.search.trim() || null, author: hs.author || null, sinceDays: hs.days || null, target: target.value || null },
            c,
          ),
        );
    if (seq !== listToken) return;
    entries.value = list;
    hasMore.value = !incoming.value && list.length >= PAGE;
    rememberAuthors(list);
    if (listEl.value) listEl.value.scrollTop = 0;
    if (!list.some((e) => e.revision === hs.selected) && !pinned.value) selectRevision(list[0]?.revision ?? null);
  } catch (e) {
    if (seq !== listToken) return;
    entries.value = [];
    error.value = toCommandError(e);
  } finally {
    if (seq === listToken) loading.value = false;
  }
}

async function loadMore() {
  if (loading.value || loadingMore.value || !hasMore.value || incoming.value) return;
  const last = entries.value[entries.value.length - 1];
  if (!last) return;
  const seq = listToken;
  loadingMore.value = true;
  try {
    const list = await runWithAuth((c) =>
      svnLog(
        path.value,
        { limit: PAGE, before: last.revision, search: hs.search.trim() || null, author: hs.author || null, sinceDays: hs.days || null, target: target.value || null },
        c,
      ),
    );
    if (seq !== listToken) return;
    const seen = new Set(entries.value.map((e) => e.revision));
    entries.value = [...entries.value, ...list.filter((e) => !seen.has(e.revision))];
    hasMore.value = list.length >= PAGE;
    rememberAuthors(list);
  } catch (e) {
    if (seq !== listToken) return;
    hasMore.value = false;
    error.value = entries.value.length ? null : toCommandError(e);
  } finally {
    if (seq === listToken) loadingMore.value = false;
  }
}
function onScroll() {
  const el = listEl.value;
  if (el && el.scrollHeight - el.scrollTop - el.clientHeight <= 80) void loadMore();
}

// ---- filters ----
const searchText = ref(hs.search);
let debounce = 0;
watch(searchText, (v) => {
  window.clearTimeout(debounce);
  debounce = window.setTimeout(() => (hs.search = v), 300);
});
watch(
  () => hs.search,
  (v) => {
    if (v !== searchText.value) searchText.value = v;
  },
);
onBeforeUnmount(() => window.clearTimeout(debounce));

const authorOptions = computed(() => [{ value: "", label: "全部作者" }, ...authors.value.map((a) => ({ value: a, label: a }))]);
const dayOptions = [
  { value: 7, label: "最近 7 天" },
  { value: 30, label: "最近 30 天" },
  { value: 90, label: "最近 90 天" },
  { value: 0, label: "全部时间" },
];
const filtersActive = computed(() => !!hs.search.trim() || !!hs.author || hs.days !== 0);
function resetFilters() {
  window.clearTimeout(debounce);
  hs.resetFilters();
  searchText.value = "";
}

watch(
  () => [path.value, incoming.value, target.value, hs.search, hs.author, hs.days],
  (now, old) => {
    if (old && now[0] !== old[0]) {
      hs.resetSelection();
      authors.value = [];
      pinned.value = null;
      // A path belongs to one working copy: drop it, the route change loads the full history.
      if (target.value) {
        clearTarget();
        return;
      }
    }
    if (old && (now[1] !== old[1] || now[2] !== old[2])) {
      hs.resetSelection();
      pinned.value = null;
    }
    if (path.value) void loadFirst();
  },
  { immediate: true },
);

// ---- selection ----
const current = computed<SvnLogEntry | null>(
  () => entries.value.find((e) => e.revision === hs.selected) ?? (pinned.value?.revision === hs.selected ? pinned.value : null),
);
function selectRevision(rev: number | null) {
  hs.selected = rev;
  hs.file = null;
  pinned.value = null;
}
async function jumpTo(rev: number) {
  if (entries.value.some((e) => e.revision === rev)) {
    selectRevision(rev);
    await nextTick();
    listEl.value?.querySelector(`[data-rev="${rev}"]`)?.scrollIntoView({ block: "nearest" });
    return;
  }
  try {
    const list = await runWithAuth((c) => svnLog(path.value, { limit: 1, before: rev + 1 }, c));
    if (list[0]?.revision === rev) {
      pinned.value = list[0];
      hs.selected = rev;
      hs.file = null;
    }
  } catch {
    /* stays on the current revision */
  }
}

// ---- files of the revision ----
const files = ref<RevisionFile[]>([]);
const filesLoading = ref(false);
const filesError = ref<CommandError | null>(null);
let filesToken = 0;
watch(
  () => [hs.selected, path.value],
  async () => {
    const rev = hs.selected;
    files.value = [];
    filesError.value = null;
    if (rev == null || !path.value) return;
    const seq = ++filesToken;
    filesLoading.value = true;
    try {
      const list = await runWithAuth((c) => svnRevisionFiles(path.value, rev, c));
      if (seq !== filesToken) return;
      files.value = list.filter((f) => f.kind !== "dir");
      if (!files.value.some((f) => f.path === hs.file)) hs.file = files.value[0]?.path ?? null;
    } catch (e) {
      if (seq !== filesToken) return;
      filesError.value = toCommandError(e);
    } finally {
      if (seq === filesToken) filesLoading.value = false;
    }
  },
  { immediate: true },
);

function onFileMenu(e: MouseEvent, file: string, action?: string) {
  if (hs.file !== file && files.value.some((f) => f.path === file)) hs.file = file;
  // Paths outside the working copy and files deleted in this revision have no history to show here.
  if (file.startsWith("/") || file === "." || action === "D") return;
  openContextMenu(e, [
    { label: "查看此文件的历史", icon: History, run: () => void router.push({ name: "history", query: { path: file } }) },
  ]);
}

const badgeOf = (action: string) => (action === "A" ? "added" : action === "D" ? "deleted" : "modified");

// ---- blame ----
const blame = ref<BlameLine[]>([]);
const blameLoading = ref(false);
const blameError = ref<CommandError | null>(null);
let blameToken = 0;
watch(
  () => [hs.mode, hs.file, hs.selected],
  async () => {
    if (hs.mode !== "blame" || !hs.file || hs.selected == null) return;
    const seq = ++blameToken;
    blameLoading.value = true;
    blameError.value = null;
    blame.value = [];
    try {
      const rev = hs.selected;
      const file = hs.file;
      const lines = await runWithAuth((c) => svnBlame(path.value, file, rev, c));
      if (seq === blameToken) blame.value = lines;
    } catch (e) {
      if (seq === blameToken) blameError.value = toCommandError(e);
    } finally {
      if (seq === blameToken) blameLoading.value = false;
    }
  },
  { immediate: true },
);

// ---- diff header ----
const curDiff = ref<DiffFile | null>(null);
const diffStat = computed(() => (curDiff.value && !curDiff.value.binary && curDiff.value.too_large == null ? curDiff.value : null));
watch(() => [hs.file, hs.selected], () => (curDiff.value = null));

async function update() {
  const res = await wc.runUpdate(path.value);
  if (res) void router.replace("/workspace");
}
function leaveIncoming() {
  void router.replace({ name: "history" });
}
</script>

<template>
  <PageTop title="历史" :sub="subText">
    <template v-if="incoming">
      <Btn variant="primary" :loading="updating" :disabled="entries.length === 0" dim @click="update">
        <ArrowDownToLine v-if="!updating" class="ic sm inv" />{{ updating ? "更新中" : "更新" }}
      </Btn>
    </template>
    <template v-else>
      <span v-if="target" class="path-tag" :title="target">
        <span class="pt-k">仅看：</span><span class="pt-v mono">{{ targetShort }}</span>
        <button type="button" class="input-btn" aria-label="回到整个工作副本的历史" @click="clearTarget"><X class="ic xs" /></button>
      </span>
      <SearchField v-model="searchText" wide filled-style placeholder="按路径或说明筛选" />
      <MenuButton v-model="hs.author" :options="authorOptions" :icon="User" neutral="" />
      <MenuButton v-model="hs.days" :options="dayOptions" :icon="Calendar" :neutral="DEFAULT_DAYS" />
    </template>
  </PageTop>

  <div v-if="incoming" class="incoming-mode">
    <ArrowDownToLine class="ic sm" /><span>服务器上的新版本{{ entries.length ? `（${entries.length} 个）` : "" }}</span><span class="grow" />
    <button type="button" class="link link-btn" @click="leaveIncoming">返回历史</button>
  </div>

  <ErrorState v-if="error && entries.length === 0" :title="incoming ? '读取传入日志失败' : '读取历史失败'" :detail="error.message">
    <Btn variant="primary" @click="loadFirst"><RefreshCw class="ic sm inv" />重试</Btn>
  </ErrorState>

  <div v-else-if="!loading && entries.length === 0" class="state-box">
    <div class="state-ic"><Search class="ic lg" /></div>
    <template v-if="incoming">
      <div class="state-title">没有新的版本</div>
      <p class="state-desc">服务器上没有比当前工作副本更新的版本。</p>
    </template>
    <template v-else-if="filtersActive">
      <div class="state-title">没有匹配的提交记录</div>
      <p class="state-desc">当前筛选条件下未找到相关版本，可以修改关键词、切换作者或放宽时间范围。</p>
      <div class="state-acts"><Btn @click="resetFilters"><RotateCcw class="ic sm" />重置筛选</Btn></div>
    </template>
    <template v-else>
      <div class="state-title">没有提交记录</div>
      <p class="state-desc">这个工作副本所在的路径下还没有版本。</p>
    </template>
  </div>

  <div v-else class="hist">
    <section ref="listEl" class="h-left h-left-flex" @scroll.passive="onScroll">
      <template v-if="loading">
        <div v-for="(w, i) in [[92, 64], [84, 58], [88, 70], [80, 52], [92, 66], [86, 60]]" :key="i" class="lrow-sk">
          <div class="lrow-sk-top"><Skeleton :w="48" /><Skeleton shape="pill" class="soft" :w="52" :h="16" /><span class="grow" /><Skeleton class="soft" :w="68" /></div>
          <Skeleton class="soft" :w="`${w[0]}%`" /><Skeleton class="soft" :w="`${w[1]}%`" />
        </div>
      </template>
      <template v-else>
        <div v-for="e in entries" :key="e.revision" :data-rev="e.revision" :class="['lrow', { sel: e.revision === hs.selected }]" @click="selectRevision(e.revision)">
          <div class="l1">
            <span class="rev mono">r{{ e.revision }}</span><span :class="['who', `t-${authorTone(e.author)}`]">{{ e.author }}</span><span class="grow" /><span class="muted mono">{{ shortDateTime(e.date) }}</span>
          </div>
          <div class="l2">{{ e.message }}</div>
        </div>
        <template v-if="loadingMore">
          <div class="more-loading"><RefreshCw class="ic sm tint-blue spin" /><span>正在加载更早的版本…</span></div>
          <div v-for="(w, i) in [[92, 64], [84, 58]]" :key="i" class="lrow-sk">
            <div class="lrow-sk-top"><Skeleton :w="48" /><Skeleton shape="pill" class="soft" :w="52" :h="16" /><span class="grow" /><Skeleton class="soft" :w="68" /></div>
            <Skeleton class="soft" :w="`${w[0]}%`" /><Skeleton class="soft" :w="`${w[1]}%`" />
          </div>
        </template>
        <div v-else-if="hasMore" class="more muted">滚动加载更早的版本</div>
        <div v-else class="more muted">已显示全部提交记录</div>
      </template>
    </section>

    <section class="h-right">
      <template v-if="current">
        <div class="rev-head">
          <div class="rh1"><span class="rev mono big">r{{ current.revision }}</span><span :class="['who', `t-${authorTone(current.author)}`]">{{ current.author }}</span><span class="muted mono">{{ fullDateTime(current.date) }}</span></div>
          <div class="rh2 selectable">{{ current.message }}</div>
        </div>
        <div v-if="filesLoading" class="ftabs"><Skeleton v-for="w in [170, 130, 200]" :key="w" shape="pill" class="soft" :w="w" :h="28" /></div>
        <div v-else-if="filesError" class="ftabs"><span class="muted">{{ filesError.message }}</span></div>
        <div v-else-if="files.length" class="ftabs">
          <button v-for="f in files" :key="f.path" type="button" :class="['ftab', { on: f.path === hs.file }]" :title="f.path" @click="hs.file = f.path" @contextmenu="onFileMenu($event, f.path, f.action)">
            <StatusBadge :kind="badgeOf(f.action)" /><span class="t">{{ splitPath(f.path).name }}</span>
          </button>
        </div>
        <template v-if="hs.file">
          <div class="dhead" @contextmenu="onFileMenu($event, hs.file, files.find((f) => f.path === hs.file)?.action)">
            <span class="dh-name">{{ splitPath(hs.file).name }}</span>
            <span class="grow" />
            <FileStat v-if="hs.mode === 'diff' && diffStat" :stat="{ added: diffStat.added, removed: diffStat.removed }" />
            <Seg :options="[{ value: 'diff', label: '差异' }, { value: 'blame', label: '逐行追溯' }]" :model-value="hs.mode" @update:model-value="hs.mode = $event" />
          </div>
          <DiffPanel v-if="hs.mode === 'diff'" :path="path" :file="hs.file" :revision="current.revision" mode="inline" @loaded="curDiff = $event" />
          <template v-else>
            <div v-if="blameLoading" class="blame"><div v-for="i in 12" :key="i" class="sk-line"><Skeleton class="soft sk-ln" /><Skeleton :w="`${[60, 78, 44, 70, 52, 84, 40, 66, 58, 74, 48, 62][i - 1]}%`" /></div></div>
            <div v-else-if="blameError" class="state-box compact">
              <div class="state-ic err"><CircleAlert class="ic lg tint-red" /></div>
              <div class="state-title">{{ blameError.kind === "binary" ? "二进制文件，无法逐行追溯" : "读取逐行追溯失败" }}</div>
              <pre v-if="blameError.kind !== 'binary'" class="state-code selectable">{{ blameError.message }}</pre>
            </div>
            <BlameView v-else :lines="blame" :highlight="current.revision" @jump="jumpTo" />
          </template>
        </template>
        <div v-else-if="!filesLoading" class="hist-right-empty">这个版本没有可显示的文件改动</div>
      </template>
      <div v-else class="hist-right-empty">{{ loading ? "" : "选择一个版本查看详情" }}</div>
    </section>
  </div>
</template>
