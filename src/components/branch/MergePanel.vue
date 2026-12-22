<script setup lang="ts">
import { t, listText } from "../../i18n";
import { ArrowRight, Check, ChevronDown, ChevronLeft, CircleAlert, CircleCheck, File as FileIcon, FolderGit2, FolderTree, GitBranch, Info, Merge, Eye, Tag, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, ref, watch, type Component } from "vue";
import type { BranchItem } from "../../api/types";
import { useBranchStore } from "../../stores/branch";
import { useMergeStore } from "../../stores/merge";
import { monthDay } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import PrecommitModal from "../commit/PrecommitModal.vue";
import RepoBrowse from "./RepoBrowse.vue";
import { useNarrow } from "../../composables/useNarrow";
import "../../styles/branch.css";

/**
 * 合并面板（branches handoff 2.6，600 宽，960 为 540）：来源、全部 / 挑几个、版本轨道、前置检查、预览。
 * 目标永远是当前工作副本。点「合并」后面板收进状态舱（220ms），合并在状态舱里进行。
 */
const br = useBranchStore();
const mg = useMergeStore();
const p = mg.panel;
const narrow = useNarrow();

const ICON: Record<string, Component> = { trunk: FolderGit2, branch: GitBranch, tag: Tag, other: GitBranch };
const target = computed(() => br.cur);
const src = computed(() => mg.src);
const srcMeta = computed(() => {
  if (src.value.kind === "trunk" && target.value.kind !== "trunk") return t("从 trunk 同步到这个分支");
  const it = mg.srcItem;
  return it ? t("{author}  {n}最近改动", { author: it.author, n: monthDay(it.date) }) : "";
});
const wcPath = computed(() => br.path);
const modeOptions = [
  { value: "pick" as const, get label() { return t("只挑几个"); } },
  { value: "all" as const, get label() { return t("全部未合并的"); } },
];
const countText = computed(() => (!p.eligible.length ? "" : p.mode === "pick" ? t("已选 {n} / {n2}", { n: p.picked.length, n2: p.eligible.length }) : t("{n} 个版本", { n: p.eligible.length })));
const mergeLabel = computed(() => (p.elPhase === "ready" && p.eligible.length ? t("合并 {n} 个版本", { n: mg.count }) : t("合并")));
const blocked = computed(() => !!mg.block);

// ---- 来源菜单（fixed 定位，面板内容区会裁剪 absolute 的弹出层） ----
const srcBtn = ref<HTMLElement | null>(null);
const pop = ref({ left: 0, top: 0 });
function placePop() {
  const r = srcBtn.value?.getBoundingClientRect();
  if (!r) return;
  pop.value = { left: Math.max(8, Math.min(r.left, window.innerWidth - 336)), top: Math.min(r.bottom + 6, window.innerHeight - 200) };
}
function toggleSrc() {
  placePop();
  p.browse = false;
  p.srcMenu = !p.srcMenu;
}
function openBrowse() {
  placePop();
  p.srcMenu = false;
  p.browse = true;
}
const options = computed(() => {
  const items = (br.repo?.items ?? []).filter((b) => b.kind !== "tag" && b.url !== br.curUrl);
  const trunk = items.filter((b) => b.kind === "trunk");
  const branches = items.filter((b) => b.kind === "branch").sort((a, b) => (a.date < b.date ? 1 : -1));
  return { trunk, branches };
});
function pickSource(b: BranchItem | string) {
  mg.setSource(typeof b === "string" ? b : b.url);
}

// ---- 预览 ----
const dry = computed(() => {
  const files = p.preview?.files ?? [];
  const mi = files.filter((f) => f.mergeinfo);
  const rest = files.filter((f) => !f.mergeinfo);
  return {
    files,
    mod: rest.filter((f) => !["A", "D"].includes(f.status) && !f.conflict).length,
    add: rest.filter((f) => f.status === "A").length,
    del: rest.filter((f) => f.status === "D").length,
    mi: mi.length,
    cf: files.filter((f) => f.conflict),
  };
});
const statusText = (f: { status: string; prop_status: string; conflict: boolean; mergeinfo: boolean }) =>
  f.conflict ? t("会冲突") : f.mergeinfo ? t("合并信息") : f.status === "A" ? t("新增") : f.status === "D" ? t("删除", { ctx: "status" }) : f.status || f.prop_status ? t("修改", { ctx: "status" }) : "";

function onClose() {
  if (p.srcMenu || p.browse) {
    p.srcMenu = false;
    p.browse = false;
  } else if (p.step === "preview") p.step = "form";
  else mg.closePanel();
}
function onDocDown(e: MouseEvent) {
  if (!(p.srcMenu || p.browse)) return;
  const el = e.target as HTMLElement;
  if (!el.closest(".nd-pop") && !el.closest(".mg-srcb")) {
    p.srcMenu = false;
    p.browse = false;
  }
}
watch(
  () => p.open,
  (o) => (o ? document.addEventListener("mousedown", onDocDown, true) : document.removeEventListener("mousedown", onDocDown, true)),
  { immediate: true },
);
watch(
  () => p.step,
  async () => {
    await nextTick();
  },
);
</script>

<template>
  <PrecommitModal
    :open="p.open && !p.hidden"
    :title="t('合并到 {name}', { name: target.name })"
    :sub="t('把其他分支的改动合并进这个工作副本。结果先留在本地，检查过再提交。')"
    tone="info"
    :width="narrow ? 540 : 600"
    :narrow="narrow"
    :card-class="p.leaving ? 'mgs to-pod' : 'mgs'"
    :body-max="narrow ? 360 : 520"
    closable
    @close="onClose"
  >
    <template #icon><Merge class="ic" /></template>
    <Transition name="mg-step" mode="out-in">
      <!-- 预览 -->
      <div v-if="p.step === 'preview'" key="preview" class="mgs-b">
        <div class="brs-h">
          <Btn variant="ghost" size="sm" icon :aria-label="t('返回')" @click="p.step = 'form'"><ChevronLeft /></Btn>
          <b>{{ t('预览合并结果') }}</b><span class="mono">svn merge --dry-run</span>
        </div>
        <template v-if="p.pvPhase === 'loading'">
          <div class="dry-sum"><span class="muted" style="margin-left: 0">{{ t('正在预览，工作副本没有变化…') }}</span></div>
          <div class="dry" aria-hidden="true"><div v-for="i in 6" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[60, 72, 52, 66, 58, 70][i - 1]}%`" /><Skeleton class="soft mg-sk-r" :w="36" :h="10" /></div></div>
        </template>
        <div v-else-if="p.pvPhase === 'error'" class="note red" role="alert">
          <CircleAlert class="ic" /><span>{{ t('没能预览。') }}<span class="mono selectable" style="display: block; margin-top: 2px; font-size: 11px">{{ p.pvError }}</span></span>
        </div>
        <template v-else>
          <div class="dry-sum">
            <span v-if="dry.mod" class="tag neu">{{ t('修改 {mod}', { mod: dry.mod }) }}</span>
            <span v-if="dry.add" class="tag add">{{ t('新增 {add}', { add: dry.add }) }}</span>
            <span v-if="dry.del" class="tag neu">{{ t('删除 {del}', { del: dry.del }) }}</span>
            <span v-if="dry.mi" class="tag pri">{{ t('合并信息 {mi}', { mi: dry.mi }) }}</span>
            <span v-if="dry.cf.length" class="tag conf">{{ t('会冲突 {n}', { n: dry.cf.length }) }}</span>
            <span class="muted">{{ t('{n} 个版本，来自 {full}', { n: mg.count, full: src.full }) }}</span>
          </div>
          <div class="dry">
            <div v-for="f in dry.files" :key="f.path" :class="['fr', { cf: f.conflict }]">
              <span class="fo-i"><FileIcon /></span>
              <span class="ell mono">{{ f.mergeinfo ? (f.path === "." ? t("根目录  svn:mergeinfo") : `${f.path}  svn:mergeinfo`) : f.path }}</span>
              <span v-if="f.conflict" class="tag conf">{{ t('会冲突') }}</span>
              <span v-else-if="f.mergeinfo" class="tag pri"><Merge class="ic" />{{ t('合并信息') }}</span>
              <span v-else class="why2">{{ statusText(f) }}</span>
            </div>
            <div v-if="!dry.files.length" class="fr"><span class="why2" style="margin: 0">{{ t('这些版本不会改动任何文件') }}</span></div>
          </div>
          <div v-if="dry.cf.length" class="note warn">
            <TriangleAlert class="ic" /><span>{{ dry.cf.length > 1 ? t("{files} 两边都改了同一处。合并会照常完成，这些文件会进入冲突状态，解决后才能提交。", { files: listText(dry.cf.map((f) => f.path.split("/").pop() ?? "")) }) : t("{files} 两边都改了同一处。合并会照常完成，这个文件会进入冲突状态，解决后才能提交。", { files: listText(dry.cf.map((f) => f.path.split("/").pop() ?? "")) }) }}</span>
          </div>
          <div v-else class="note"><Info class="ic" /><span>{{ t('没有会冲突的文件。合并后这 {n} 处改动都是本地改动，检查过再提交。', { n: dry.files.length }) }}</span></div>
        </template>
      </div>

      <!-- 表单 -->
      <div v-else key="form" class="mgs-b">
        <div class="mg-route">
          <div class="mg-end">
            <span class="lab">{{ t('来源') }}</span>
            <button ref="srcBtn" type="button" class="mg-srcb" aria-haspopup="menu" :aria-expanded="p.srcMenu" data-autofocus @click="toggleSrc">
              <span :class="['br-tile', { tag: src.kind === 'tag' }]"><component :is="ICON[src.kind]" /></span>
              <span v-if="p.srcUrl" class="br-n"><span v-if="src.pre" class="pre">{{ src.pre }}</span>{{ src.name }}</span>
              <span v-else class="br-n">{{ t('选择来源') }}</span>
              <ChevronDown class="ic" />
            </button>
            <span class="meta">{{ srcMeta }}</span>
          </div>
          <div class="mg-arrow"><ArrowRight /></div>
          <div class="mg-end">
            <span class="lab">{{ t('合并到') }}</span>
            <div class="mg-tgt">
              <span :class="['br-tile', { tag: target.kind === 'tag' }]"><component :is="ICON[target.kind]" /></span>
              <span class="br-n"><span v-if="target.pre" class="pre">{{ target.pre }}</span>{{ target.name }}</span>
              <span class="br-rv">r{{ br.curRev ?? "" }}</span>
            </div>
            <span class="meta mono" :title="wcPath">{{ wcPath }}</span>
          </div>
        </div>

        <div v-if="mg.block?.kind === 'local'" class="blk" role="alert">
          <span class="bi"><CircleAlert /></span>
          <div>
            <h5>{{ mg.block.conflicts ? t("有 {n} 个本地改动，其中 {conflicts} 个冲突", { n: mg.block.n, conflicts: mg.block.conflicts }) : t("有 {n} 个本地改动", { n: mg.block.n }) }}</h5>
            <p>{{ t('合并的结果会和你的改动混在一起，没法单独撤销。先把它们提交或贮藏起来。') }}</p>
            <div class="acts">
              <Btn v-if="mg.block.conflicts" variant="out" size="xs" @click="mg.goResolve()">{{ t('去解决冲突') }}</Btn>
              <template v-else>
                <Btn variant="out" size="xs" @click="mg.goCommit()">{{ t('去提交') }}</Btn>
                <Btn variant="out" size="xs" @click="mg.stashFirst()">{{ t('贮藏改动…') }}</Btn>
              </template>
            </div>
          </div>
        </div>
        <div v-else-if="mg.block?.kind === 'mixed'" class="blk warn" role="alert">
          <span class="bi"><TriangleAlert /></span>
          <div>
            <h5>{{ t('工作副本里的版本不一致（r{min} 到 r{max}）', { min: mg.block.min, max: mg.block.max }) }}</h5>
            <p>{{ t('先更新到同一个版本，再合并，免得结果里混进旧文件。') }}</p>
            <div class="acts"><Btn variant="out" size="xs" :loading="p.updating" @click="mg.updateFirst()">{{ t('先更新') }}</Btn></div>
          </div>
        </div>

        <div class="mg-sec">{{ t('合并哪些版本') }}<span class="ct">{{ p.elPhase === "ready" ? countText : "" }}</span></div>
        <template v-if="p.elPhase === 'loading' || p.elPhase === 'idle'">
          <div class="mg-sec" style="margin-top: 0" aria-hidden="true"><Skeleton shape="pill" :w="168" :h="28" /></div>
          <div class="revs" aria-hidden="true">
            <div v-for="i in 4" :key="i" class="rvr"><span class="node" /><Skeleton :w="36" /><Skeleton :w="`${[70, 54, 62, 48][i - 1]}%`" /><Skeleton class="soft" :w="64" :h="10" /></div>
          </div>
          <div class="mg-cmd" aria-hidden="true"><span>{{ t('将执行') }}</span><Skeleton class="soft" :w="260" :h="10" /></div>
        </template>
        <div v-else-if="p.elPhase === 'error'" class="note red" role="alert">
          <CircleAlert class="ic" /><span>{{ t('没能读取可以合并的版本。') }}<span class="mono selectable" style="display: block; margin-top: 2px; font-size: 11px; overflow-wrap: anywhere">{{ p.elError }}</span><Btn variant="out" size="xs" style="margin-top: 6px" @click="mg.loadEligible()">{{ t('重试') }}</Btn></span>
        </div>
        <div v-else-if="!p.srcUrl" class="revs-empty">
          <div class="ic-box"><Info /></div>
          <div><b>{{ t('先选一个来源') }}</b><p>{{ t('仓库里还没有可以合并的分支，可以从仓库里选一个目录。') }}</p></div>
        </div>
        <div v-else-if="!p.eligible.length" class="revs-empty">
          <div class="ic-box ok"><CircleCheck /></div>
          <div><b>{{ t('没有可以合并的版本') }}</b><p>{{ t('按 svn:mergeinfo 的记录，{name} 的改动都已经合并到 {name2} 了。', { name: src.name, name2: target.name }) }}</p></div>
        </div>
        <template v-else>
          <div class="mg-sec" style="margin-top: 0">
            <Seg :options="modeOptions" :model-value="p.mode" @update:model-value="mg.setMode($event)" />
          </div>
          <div :class="['revs', { pick: p.mode === 'pick', dim: blocked }]" :role="p.mode === 'pick' ? 'group' : 'list'" :aria-label="t('可以合并的版本')">
            <template v-if="p.mode === 'pick'">
              <button v-for="r in p.eligible" :key="r.revision" type="button" :class="['rvr', { off: !p.picked.includes(r.revision) }]" role="checkbox" :aria-checked="p.picked.includes(r.revision)" @click="mg.togglePick(r.revision)">
                <span class="node"><span :class="['cb', { on: p.picked.includes(r.revision) }]"><Check v-if="p.picked.includes(r.revision)" class="ic" /></span></span>
                <span class="rn">r{{ r.revision }}</span><span class="rm">{{ r.message.split("\n")[0] }}</span>
                <span class="rw"><b>{{ r.author }}</b><span>{{ monthDay(r.date) }}</span></span>
              </button>
            </template>
            <template v-else>
              <div v-for="r in p.eligible" :key="r.revision" class="rvr">
                <span class="node" />
                <span class="rn">r{{ r.revision }}</span><span class="rm">{{ r.message.split("\n")[0] }}</span>
                <span class="rw"><b>{{ r.author }}</b><span>{{ monthDay(r.date) }}</span></span>
              </div>
            </template>
          </div>
          <div class="mg-cmd"><span>{{ t('将执行') }}</span><span class="mono">{{ mg.command }}</span></div>
          <div v-if="p.prePhase === 'ready' && !blocked" class="mg-pass">
            <span class="pc"><CircleCheck />{{ t('没有本地改动') }}</span>
            <span class="pc"><CircleCheck />{{ t('都在 r{max_rev}，没有混合版本', { max_rev: p.pre?.max_rev ?? "" }) }}</span>
          </div>
          <div class="note info"><Info class="ic" /><span>{{ t('合并前会存一条快照。合并结果是本地改动，提交前随时可以撤销。') }}</span></div>
        </template>
      </div>
    </Transition>

    <!-- 来源菜单、仓库浏览 -->
    <Teleport to="body">
      <div v-if="p.open && p.srcMenu" class="nd-pop wide fx" :style="{ left: pop.left + 'px', top: pop.top + 'px' }" role="menu">
        <template v-if="options.trunk.length && target.kind !== 'trunk'">
          <button v-for="b in options.trunk" :key="b.url" type="button" class="side-menu-item" role="menuitem" @click="pickSource(b)">
            <span class="br-tile"><FolderGit2 /></span><span class="m-t"><span class="br-n">trunk</span><span class="m-s">{{ t('从 trunk 同步到这个分支') }}</span></span><Check v-if="p.srcUrl === b.url" class="ic menu-check" />
          </button>
        </template>
        <div v-if="options.branches.length" class="m-h">{{ target.kind === "trunk" ? t("分支") : t("其他分支") }}</div>
        <button v-for="b in options.branches" :key="b.url" type="button" class="side-menu-item" role="menuitem" @click="pickSource(b)">
          <span class="br-tile"><GitBranch /></span><span class="m-t"><span class="br-n"><span class="pre">branches/</span>{{ b.name }}</span><span class="m-s">{{ b.author }}  {{ monthDay(b.date) }}</span></span><Check v-if="p.srcUrl === b.url" class="ic menu-check" />
        </button>
        <div class="m-sep" />
        <button type="button" class="side-menu-item" role="menuitem" @click="openBrowse"><FolderTree class="ic" /><span class="m-t">{{ t('从仓库里选…') }}</span></button>
      </div>
      <div v-if="p.open && p.browse" class="nd-pop wide fx" :style="{ left: pop.left + 'px', top: pop.top + 'px' }"><RepoBrowse :root="br.layout?.repo_root ?? br.projectRoot ?? ''" @pick="pickSource" /></div>
    </Teleport>

    <template #footer>
      <template v-if="p.step === 'preview'">
        <span />
        <span class="pk-acts">
          <Btn variant="out" @click="p.step = 'form'">{{ t('返回') }}</Btn>
          <Btn variant="primary" :disabled="!mg.canMerge || p.pvPhase !== 'ready'" @click="mg.runMerge()"><Merge class="ic" />{{ mergeLabel }}</Btn>
        </span>
      </template>
      <template v-else>
        <Btn variant="out" :disabled="!mg.canMerge" @click="mg.openPreview()"><Eye class="ic" />{{ t('预览改动') }}</Btn>
        <span class="pk-acts">
          <Btn variant="out" @click="mg.closePanel()">{{ t('取消') }}</Btn>
          <Btn variant="primary" :disabled="!mg.canMerge" @click="mg.runMerge()"><Merge class="ic" />{{ mergeLabel }}</Btn>
        </span>
      </template>
    </template>
  </PrecommitModal>
</template>
