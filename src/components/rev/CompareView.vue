<script setup lang="ts">
import { t, clauses } from "../../i18n";
import { FileDown, ArrowLeft, ArrowLeftRight, ChevronDown, ChevronRight, CircleAlert, FileClock, FileX, Folder, GitCompareArrows, Monitor, RefreshCw } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { openDialog } from "../../api/bridge";
import { useCompareStore } from "../../stores/compare";
import { useNarrow } from "../../composables/useNarrow";
import { useRestoreStore } from "../../stores/restore";
import { usePatchStore } from "../../stores/patch";
import { useWorkspaceStore } from "../../stores/workspace";
import { goto } from "../../stores/branch";
import { useWsViewStore } from "../../stores/wsView";
import { relativeDateTime } from "../../utils/format";
import { middleEllipsis, splitPath } from "../../utils/wc";
import DiffTools from "../diff/DiffTools.vue";
import DiffPanel from "../diff/DiffPanel.vue";
import Btn from "../ui/Btn.vue";
import EmptyState from "../ui/EmptyState.vue";
import ErrorState from "../ui/ErrorState.vue";
import FileStat from "../ui/FileStat.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/aftercommit.css";

/** 比较两个版本（after-commit handoff 4.2）：占历史页整个画布。左列文件（文件名优先，路径省略），右侧差异。 */
const cmp = useCompareStore();
const rs = useRestoreStore();
const pt = usePatchStore();
const ws = useWorkspaceStore();
const narrow = useNarrow();
const st = cmp.st;
const mode = ref<"split" | "inline">("inline");
const scopeMenu = ref(false);

const dayName = (iso: string) => relativeDateTime(iso);
const sideText = (s: typeof st.a, wcRev: number | null) =>
  s ? (s.rev === "WORKING" ? t("工作副本 r{rev}，含本地改动", { rev: wcRev ?? "" }) : s.author ? clauses([`r${s.rev} ${s.author}`, dayName(s.date)]) : `r${s.rev}`) : "";
const revOnly = (s: typeof st.a) => (s ? (s.rev === "WORKING" ? t("工作副本") : `r${s.rev}`) : "");
const ITEM_BADGE = { added: "A", deleted: "D", modified: "M", none: "M" } as const;
const ITEM_NAME = { get added() { return t("新增"); }, get deleted() { return t("删除"); }, get modified() { return t("修改"); }, get none() { return t("属性"); } } as const;

const aNum = computed(() => (typeof st.a?.rev === "number" ? st.a.rev : null));
const bLabel = computed(() => (st.b?.rev === "WORKING" ? t("工作副本") : `r${st.b?.rev}`));
const sel = computed(() => cmp.selFile);
const scopeLabel = computed(() => (st.single ? splitPath(st.target).name : st.target === "." ? t("整个工作副本") : middleEllipsis(st.target, 28)));
const curDiff = ref<{ added: number; removed: number } | null>(null);
const statOf = (path: string) => st.stats[path] ?? null;
const swappedStat = (s: { added: number; removed: number } | null) => (s ? (st.swapped ? { added: s.removed, removed: s.added } : s) : null);

/** 选中的文件在比较里的特殊情况：右边没有它、改名的旧名、有冲突。 */
const special = computed(() => {
  const f = sel.value;
  if (!f) return null;
  if (f.conflicted && cmp.toWorking) return "conflict" as const;
  if (f.item === "deleted" && f.renameTo) return "renamed" as const;
  if (f.item === "deleted") return "deleted" as const;
  return null;
});
const delRev = computed(() => st.middle.find((e) => e.changed_paths.some((c) => c.action === "D" && (c.path.endsWith(`/${sel.value?.full}`) || c.path === sel.value?.full)))?.revision ?? null);

function onKey(e: KeyboardEvent) {
  if (!st.open || e.key !== "Escape" || e.defaultPrevented) return;
  if (document.querySelector(".dlg-root")) return;
  e.stopPropagation();
  if (scopeMenu.value) scopeMenu.value = false;
  else cmp.close();
}
function onDown(e: MouseEvent) {
  if (scopeMenu.value && !(e.target as HTMLElement).closest(".cmp-scope-w")) scopeMenu.value = false;
}
onMounted(() => {
  window.addEventListener("keydown", onKey, true);
  document.addEventListener("mousedown", onDown, true);
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey, true);
  document.removeEventListener("mousedown", onDown, true);
});

async function pickOther() {
  scopeMenu.value = false;
  const picked = await openDialog({ directory: true, defaultPath: cmp.path, title: t("选择要比较的文件夹") });
  const abs = Array.isArray(picked) ? picked[0] : picked;
  if (!abs) return;
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "");
  const root = norm(cmp.path);
  const p = norm(abs);
  if (p === root) return cmp.setTarget(".");
  if (p.startsWith(`${root}/`)) cmp.setTarget(p.slice(root.length + 1));
}
function savePatch() {
  if (aNum.value === null || !st.b) return;
  const a = aNum.value;
  const b = st.b.rev;
  const base = ws.current?.name ?? "repo";
  void pt.openSave({
    kind: "cmp",
    source: { compare: { rev_a: a, rev_b: b, target: st.target === "." ? null : st.target } },
    desc: t("r{a} 到 {b} 之间的差异写成补丁文件。打到 r{a} 的代码上，就得到 {b} 的样子。", { a, b: b === "WORKING" ? t("工作副本") : `r${b}` }),
    defaultName: `${base}-r${a}-${b === "WORKING" ? t("工作副本") : `r${b}`}.patch`,
  });
}
function restoreSel() {
  const f = sel.value;
  if (!f || aNum.value === null) return;
  void rs.open(f.full, aNum.value, st.a?.author ? clauses([st.a.author, dayName(st.a.date)]) : "");
}
function toConflict() {
  const view = useWsViewStore();
  if (sel.value) {
    view.selected = [sel.value.full];
    view.focus = sel.value.full;
  }
  goto("/conflict");
}
function onLoaded(d: { binary: boolean; too_large: number | null; added: number; removed: number } | null) {
  const n = d && !d.binary && d.too_large == null ? { added: d.added, removed: d.removed } : null;
  if (n?.added === curDiff.value?.added && n?.removed === curDiff.value?.removed && !!n === !!curDiff.value) return;
  curDiff.value = n;
}
const diffFile = computed(() => sel.value?.full ?? "");
const dirOf = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
</script>

<template>
  <div class="h2-bar cmp-bar">
    <Btn variant="ghost" size="sm" icon :title="t('返回历史（Esc）')" :aria-label="t('返回历史')" @click="cmp.close()"><ArrowLeft class="ic" /></Btn>
    <h1>{{ t("比较") }}</h1>
    <span class="cmp-pair" role="group" :aria-label="t('比较的两个版本')">
      <span class="cmp-v" :title="sideText(st.a, cmp.wcRev)"><b>{{ narrow ? revOnly(st.a) : "" }}</b><template v-if="!narrow"><Monitor v-if="st.a?.rev === 'WORKING'" class="ic" />{{ sideText(st.a, cmp.wcRev) }}</template></span>
      <Btn class="cmp-sw" variant="ghost" size="xs" icon :title="t('交换两边')" :aria-label="t('交换两边')" :disabled="cmp.toWorking || st.single" @click="cmp.swap()"><ArrowLeftRight class="ic" /></Btn>
      <span class="cmp-v" :class="{ wc: st.b?.rev === 'WORKING' }" :title="sideText(st.b, cmp.wcRev)"><b>{{ narrow ? revOnly(st.b) : "" }}</b><template v-if="!narrow"><Monitor v-if="st.b?.rev === 'WORKING'" class="ic" />{{ sideText(st.b, cmp.wcRev) }}</template></span>
    </span>
    <span class="h2-sp" />
    <Btn variant="glass" :icon="narrow" :title="narrow ? t('保存为补丁') : undefined" :aria-label="t('保存为补丁')" :disabled="st.phase !== 'ready' || !cmp.shown.length" @click="savePatch"><FileDown class="ic" /><template v-if="!narrow">{{ t("保存为补丁") }}</template></Btn>
    <span class="cmp-scope-w">
      <Btn v-if="st.single" variant="glass" disabled><Folder class="ic sm" /><span class="mono">{{ scopeLabel }}</span></Btn>
      <template v-else>
        <Btn variant="glass" :on="scopeMenu" aria-haspopup="menu" :aria-expanded="scopeMenu" @click="scopeMenu = !scopeMenu"><Folder class="ic sm" /><span class="gn">{{ scopeLabel }}</span><ChevronDown class="ic sm" /></Btn>
        <Transition name="pop">
          <div v-if="scopeMenu" class="menu-pop" role="menu" :aria-label="t('比较哪里')">
            <div class="m-h">{{ t("比较哪里") }}</div>
            <button type="button" class="side-menu-item" role="menuitemradio" :aria-checked="st.target === '.'" @click="scopeMenu = false; cmp.setTarget('.')"><Folder class="ic" /><span class="m-t">{{ t("整个工作副本") }}</span></button>
            <template v-if="cmp.dirs.length">
              <div class="m-sep" />
              <button v-for="d in cmp.dirs" :key="d.dir" type="button" class="side-menu-item" role="menuitemradio" :aria-checked="st.target === d.dir" @click="scopeMenu = false; cmp.setTarget(d.dir)"><Folder class="ic" /><span class="m-t mono">{{ d.dir }}<span class="m-s">{{ t("{n} 个文件有变化", { n: d.n }) }}</span></span></button>
            </template>
            <div class="m-sep" />
            <button type="button" class="side-menu-item" role="menuitem" @click="pickOther"><Folder class="ic" /><span class="m-t">{{ t("选别的路径…") }}</span></button>
          </div>
        </Transition>
      </template>
    </span>
  </div>

  <div class="h2-canvas cmp-canvas">
    <section :class="['paper', 'cmp-list', { wide: st.phase === 'error' || (st.phase === 'ready' && !cmp.shown.length) }]" :aria-label="t('有变化的文件')">
      <div v-if="st.phase === 'loading'" class="cmp-load" aria-hidden="true">
        <div class="cmp-sum"><Skeleton :w="120" :h="12" /></div>
        <div v-for="w in [60, 72, 48, 66, 54]" :key="w" class="cmp-tr"><Skeleton shape="sq" /><Skeleton :w="`${w}%`" /></div>
      </div>
      <ErrorState v-else-if="st.phase === 'error'" :title="t('没能比较这两个版本')" :detail="st.error"><Btn variant="primary" @click="cmp.load()"><RefreshCw class="ic sm inv" />{{ t("重试") }}</Btn></ErrorState>
      <EmptyState v-else-if="!cmp.shown.length" :title="t('没有差异')" :desc="t('{a} 和 {b}之间，{target} 没有变化。', { a: revOnly(st.a), b: bLabel, target: st.target === '.' ? t('整个工作副本') : st.target })">
        <template #icon><GitCompareArrows /></template>
        <Btn v-if="st.target !== '.' && !st.single" @click="cmp.setTarget('.')">{{ t("比较整个工作副本") }}</Btn>
      </EmptyState>
      <template v-else>
        <div class="cmp-sum">
          <b>{{ t("{n} 个文件有变化", { n: cmp.shown.length }) }}</b>
          <FileStat v-if="cmp.totals.added || cmp.totals.removed" :stat="cmp.totals" />
        </div>
        <div v-if="st.middle.length > 0 && !cmp.toWorking" :class="['cmp-revs', { open: st.middleOpen }]">
          <button type="button" class="cmp-rh" :aria-expanded="st.middleOpen" @click="st.middleOpen = !st.middleOpen">
            <ChevronRight class="chev" /><span>{{ t("中间有 {n} 次提交", { n: st.middle.length }) }}</span><span class="muted">r{{ st.middle[0].revision }} – r{{ st.middle[st.middle.length - 1].revision }}</span>
          </button>
          <div class="cmp-rl"><div>
            <div v-for="e in st.middle" :key="e.revision" class="cmp-r"><span class="mono">r{{ e.revision }}</span><span class="ell">{{ e.message.split("\n")[0] }}</span><span class="muted">{{ e.author }}</span></div>
          </div></div>
        </div>
        <div class="cmp-files" role="listbox" :aria-label="t('文件')">
          <button v-for="f in cmp.shown" :key="f.path" type="button" role="option" :aria-selected="f.path === st.sel" :class="['cmp-tr', { sel: f.path === st.sel }]" :title="f.full" @click="st.sel = f.path">
            <span :class="['badge', f.conflicted ? 'C' : ITEM_BADGE[f.item]]" :aria-label="ITEM_NAME[f.item]">{{ f.conflicted ? "C" : ITEM_BADGE[f.item] }}</span>
            <span class="cn ell">{{ splitPath(f.full).name }}</span>
            <span class="cd ell mono">&lrm;{{ dirOf(f.full) }}&lrm;</span>
            <span v-if="f.renameTo" class="tag neu sm">{{ t("改名为 {name}", { name: splitPath(f.renameTo).name }) }}</span>
            <span v-else-if="f.renameFrom" class="tag neu sm">{{ t("由 {name} 改名", { name: splitPath(f.renameFrom).name }) }}</span>
            <span v-if="f.local_change && cmp.toWorking" class="tag mod sm">{{ t("本地改动") }}</span>
            <FileStat v-if="swappedStat(statOf(f.path))" class="num" :stat="swappedStat(statOf(f.path))" />
          </button>
        </div>
      </template>
    </section>

    <section v-if="st.phase !== 'error' && (st.phase === 'loading' || cmp.shown.length)" class="paper cmp-diff">
      <template v-if="sel">
        <div class="cmp-dh">
          <span :class="['badge', sel.conflicted ? 'C' : ITEM_BADGE[sel.item]]">{{ sel.conflicted ? "C" : ITEM_BADGE[sel.item] }}</span>
          <div class="cmp-dt">
            <div class="fn ell">{{ splitPath(sel.full).name }}</div>
            <div class="fp ell mono" :title="sel.full">&lrm;{{ dirOf(sel.full) || t('工作副本根目录') }}&lrm;</div>
          </div>
          <span class="tag neu mono">{{ revOnly(st.a) }} → {{ revOnly(st.b) }}</span>
          <FileStat v-if="curDiff" :stat="curDiff" />
          <Seg :options="[{ value: 'split', label: t('并排') }, { value: 'inline', label: t('行内') }]" :model-value="mode" :aria-label="t('差异方式')" @update:model-value="mode = $event" />
          <DiffTools :ext="!special && curDiff && aNum !== null ? { wcPath: cmp.path, file: diffFile, revA: aNum, revB: st.b?.rev ?? 'WORKING' } : null" />
          <Btn v-if="aNum !== null && sel.item !== 'added'" variant="ghost" size="sm" icon :title="t('把这个文件恢复成 r{rev} 的样子', { rev: aNum })" :aria-label="t('把这个文件恢复成 r{rev} 的样子', { rev: aNum })" @click="restoreSel"><FileClock class="ic" /></Btn>
        </div>
        <div v-if="special === 'conflict'" class="dp-card red cmp-sp">
          <div class="dp-ic"><CircleAlert class="ic" /></div>
          <div class="dp-t"><h4>{{ t("这个文件有冲突") }}</h4><p>{{ t("工作副本里的内容带着冲突标记，比较结果没有意义。先解决冲突再比较。") }}</p><Btn variant="primary" size="sm" @click="toConflict">{{ t("去解决") }}</Btn></div>
        </div>
        <div v-else-if="special === 'renamed'" class="h2-ph cmp-sp"><FileX class="ic" /><h4>{{ t("改名为 {name}", { name: splitPath(sel.renameTo ?? '').name }) }}</h4><p>{{ t("内容的变化在 {name} 那一行里看。", { name: splitPath(sel.renameTo ?? '').name }) }}</p></div>
        <div v-else-if="special === 'deleted'" class="h2-ph cmp-sp"><FileX class="ic" /><h4>{{ t("{b} 里没有这个文件", { b: bLabel }) }}</h4><p>{{ delRev ? t('在 r{rev} 被删除', { rev: delRev }) : t('在这两个版本之间被删除') }}{{ statOf(sel.path) ? t('，删除前有 {n} 行', { n: (st.swapped ? statOf(sel.path)?.added : statOf(sel.path)?.removed) ?? 0 }) : "" }}{{ delRev ? t("。要拿回来，在 r{rev} 的修订详情里对它用「恢复这个文件」。", { rev: delRev }) : t("。要拿回来，在修订详情里对它用「恢复这个文件」。") }}</p></div>
        <DiffPanel v-else :path="cmp.path" :file="diffFile" :compare="{ a: aNum ?? 0, b: st.b?.rev ?? 'WORKING' }" :mode="mode" @loaded="onLoaded" />
      </template>
      <div v-else-if="st.phase === 'loading'" class="cmp-dh" aria-hidden="true"><Skeleton shape="sq" /><div class="cmp-dt"><Skeleton :w="160" :h="13" /></div></div>
      <div v-else class="h2-empty">{{ t("选择一个文件查看差异") }}</div>
    </section>
  </div>
</template>
