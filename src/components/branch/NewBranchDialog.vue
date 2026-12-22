<script setup lang="ts">
import { T } from "../../i18n/T";
import { t } from "../../i18n";
import { Check, ChevronDown, CircleAlert, FolderGit2, FolderTree, GitBranch, GitBranchPlus, Info, Tag } from "lucide-vue-next";
import { computed, onBeforeUnmount, watch, type Component } from "vue";
import { useBranchStore } from "../../stores/branch";
import { refOf } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import RepoBrowse from "./RepoBrowse.vue";
import "../../styles/changelist.css";
import "../../styles/branch.css";

/** 新建分支 / 标签（branches handoff 2.5，520 宽）：svn copy 在服务器上完成。 */
const br = useBranchStore();
const nb = br.nb;

const ICON: Record<string, Component> = { trunk: FolderGit2, branch: GitBranch, tag: Tag, other: GitBranch };
const src = computed(() => refOf(nb.srcUrl));
const kindOptions = [
  { value: "branch" as const, get label() { return t("分支", { ctx: "kind" }); } },
  { value: "tag" as const, get label() { return t("标签", { ctx: "kind" }); } },
];
const revOptions = computed(() => [
  { value: "head" as const, label: br.nbHeadRev ? t("最新 r{rev}", { rev: br.nbHeadRev }) : t("最新") },
  ...(nb.srcIsWc && br.curRev ? [{ value: "wc" as const, label: t("工作副本 r{curRev}", { curRev: br.curRev }) }] : []),
  { value: "rev" as const, label: t("指定版本") },
]);
const others = computed(() =>
  (br.repo?.items ?? [])
    .filter((b) => b.url !== br.curUrl)
    .sort((a, b) => (a.kind === "trunk" ? -1 : b.kind === "trunk" ? 1 : a.date < b.date ? 1 : -1))
    .slice(0, 4),
);
const revText = computed(() => (nb.revMode === "rev" && nb.rev ? `r${nb.rev}` : nb.revMode === "wc" && br.curRev ? `r${br.curRev}` : br.nbHeadRev ? `r${br.nbHeadRev}` : t("最新版本")));
const placeholder = computed(() => (nb.kind === "tag" ? t("例如 v3.9.0") : t("例如 feature-channel-fee-tier")));
const rootUrl = computed(() => br.projectRoot ?? br.layout?.repo_root ?? "");
const warnDir = computed(() => !br.nbDir);
const running = computed(() => nb.phase === "running");
const submitLabel = computed(() => (nb.err ? t("重试") : nb.kind === "tag" ? t("创建标签") : nb.switchAfter && br.nbCanSwitch ? t("创建分支并切换") : t("创建分支")));
const showSwitch = computed(() => nb.kind === "branch");

function onMsg(e: Event) {
  nb.message = (e.target as HTMLInputElement).value;
  nb.msgTouched = true;
}
function onRev(e: Event) {
  const el = e.target as HTMLInputElement;
  nb.rev = el.value.replace(/\D/g, "");
  el.value = nb.rev;
  nb.revErr = "";
}
function onName() {
  nb.nameErr = "";
  nb.err = "";
}
function pickSrc(url: string) {
  br.setSource(url, refOf(url).full, url === br.curUrl);
}
function pickDirRoot() {
  const dir = nb.kind === "branch" ? "branches" : "tags";
  br.setDir(`${rootUrl.value}/${dir}`, true);
}
function toggle(which: "src" | "dir") {
  if (which === "src") {
    nb.srcMenu = !nb.srcMenu;
    nb.dirMenu = false;
  } else {
    nb.dirMenu = !nb.dirMenu;
    nb.srcMenu = false;
  }
  nb.browse = null;
}
function onDown(e: MouseEvent) {
  if (!(nb.srcMenu || nb.dirMenu || nb.browse)) return;
  if (!(e.target as HTMLElement).closest(".nd-wrap")) {
    nb.srcMenu = false;
    nb.dirMenu = false;
    nb.browse = null;
  }
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && (nb.srcMenu || nb.dirMenu || nb.browse)) {
    e.stopPropagation();
    nb.srcMenu = false;
    nb.dirMenu = false;
    nb.browse = null;
  }
}
watch(
  () => nb.open,
  (o) => {
    if (o) {
      document.addEventListener("mousedown", onDown, true);
      document.addEventListener("keydown", onKey, true);
    } else {
      document.removeEventListener("mousedown", onDown, true);
      document.removeEventListener("keydown", onKey, true);
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDown, true);
  document.removeEventListener("keydown", onKey, true);
});
</script>

<template>
  <Dialog :open="nb.open" :title="nb.kind === 'tag' ? t('新建标签') : t('新建分支')" :width="520" :icon="nb.kind === 'tag' ? Tag : GitBranchPlus" :closable="!running" :backdrop-close="!running" @close="br.closeNew()">
    <div class="nd-form nd-dlg">
      <p class="dlg-p">{{ nb.kind === "tag" ? t("在服务器上把代码复制一份作为新标签（标签，通常用来标记一次发布）。不用上传本地文件，几秒就能完成。") : t("在服务器上把代码复制一份作为新分支。不用上传本地文件，几秒就能完成。") }}</p>
      <div class="fld">
        <label>{{ t('类型') }}</label>
        <Seg :options="kindOptions" :model-value="nb.kind" @update:model-value="br.setKind($event)" />
      </div>
      <div class="fld">
        <label>{{ t('来源') }}</label>
        <div class="nd-wrap">
          <button type="button" class="sel-btn nd-src" aria-haspopup="menu" :aria-expanded="nb.srcMenu" :disabled="running" @click="toggle('src')">
            <span :class="['br-tile', { tag: src.kind === 'tag' }]"><component :is="ICON[src.kind]" /></span>
            <span class="br-n ell">{{ nb.srcName }}</span>
            <span v-if="nb.srcIsWc" class="tag neu sm">{{ t('当前工作副本') }}</span>
            <ChevronDown class="ic" />
          </button>
          <div v-if="nb.srcMenu" class="nd-pop" role="menu">
            <div class="m-h">{{ t('从哪里复制') }}</div>
            <button type="button" class="side-menu-item" role="menuitem" @click="pickSrc(br.curUrl)">
              <span :class="['br-tile', { tag: br.cur.kind === 'tag' }]"><component :is="ICON[br.cur.kind]" /></span>
              <span class="m-t"><span class="br-n">{{ br.cur.full }}</span><span class="m-s">{{ t('当前工作副本') }}</span></span>
              <Check v-if="nb.srcIsWc" class="ic menu-check" />
            </button>
            <template v-if="others.length">
              <div class="m-h">{{ t('仓库里的其他位置') }}</div>
              <button v-for="b in others" :key="b.url" type="button" class="side-menu-item" role="menuitem" @click="pickSrc(b.url)">
                <span :class="['br-tile', { tag: b.kind === 'tag' }]"><component :is="ICON[b.kind]" /></span>
                <span class="m-t"><span class="br-n">{{ refOf(b.url).full }}</span></span>
                <Check v-if="!nb.srcIsWc && nb.srcUrl === b.url" class="ic menu-check" />
              </button>
            </template>
            <div class="m-sep" />
            <button type="button" class="side-menu-item" role="menuitem" @click="nb.srcMenu = false; nb.browse = 'src'">
              <FolderTree class="ic" /><span class="m-t">{{ t('从仓库里选…') }}</span>
            </button>
          </div>
          <div v-if="nb.browse === 'src'" class="nd-pop wide"><RepoBrowse :root="br.layout?.repo_root ?? rootUrl" @pick="pickSrc" /></div>
        </div>
      </div>
      <div class="fld">
        <label>{{ t('版本') }}</label>
        <div>
          <div class="fld-in">
            <Seg :options="revOptions" :model-value="nb.revMode" @update:model-value="nb.revMode = $event" />
            <label v-if="nb.revMode === 'rev'" class="inp-s">r<input :value="nb.rev" inputmode="numeric" :placeholder="t('版本号')" :aria-label="t('指定版本')" :aria-invalid="!!nb.revErr" @input="onRev" /></label>
          </div>
          <div v-if="nb.revErr" class="fe" role="alert"><CircleAlert class="ic" />{{ nb.revErr }}</div>
        </div>
      </div>
      <div class="fld top">
        <label for="nb-name">{{ t('名称') }}</label>
        <div class="nd-wrap block">
          <div :class="['inp', 'nd-name', { err: !!br.nbNameError }]">
            <button type="button" :class="['pfx', { warn: warnDir }]" aria-haspopup="menu" :aria-expanded="nb.dirMenu" :disabled="running" @click="toggle('dir')">
              <FolderTree v-if="warnDir" class="ic" />{{ br.nbDirLabel }}<ChevronDown v-if="!warnDir" class="ic" />
            </button>
            <input
              id="nb-name"
              v-model="nb.name"
              data-autofocus
              type="text"
              :placeholder="placeholder"
              spellcheck="false"
              maxlength="120"
              :disabled="running"
              :aria-invalid="!!br.nbNameError"
              aria-describedby="nb-name-hint"
              @input="onName"
              @keydown.enter.prevent="br.createNew()"
            />
          </div>
          <div id="nb-name-hint">
            <div v-if="br.nbNameError" class="fe" role="alert"><CircleAlert />{{ br.nbNameError }}</div>
            <div v-else class="fh">{{ br.nbToUrl || (warnDir ? (nb.kind === "tag" ? t("先选择放标签的目录") : t("先选择放分支的目录")) : "") }}</div>
          </div>
          <div v-if="nb.dirMenu" class="nd-pop below-name" role="menu">
            <template v-if="br.nbMissing">
              <div class="m-h">{{ t('仓库里没有 {dir} 目录', { dir: nb.kind === "branch" ? "branches" : "tags" }) }}</div>
              <button type="button" class="side-menu-item" role="menuitem" :disabled="!rootUrl" @click="pickDirRoot">
                <GitBranchPlus class="ic" /><span class="m-t">{{ t('新建 {dir}/ 目录', { dir: nb.kind === "branch" ? "branches" : "tags" }) }}<span class="m-s">{{ t('放在项目根目录下，创建时一起建好') }}</span></span>
              </button>
            </template>
            <button v-else-if="br.nbDir" type="button" class="side-menu-item" role="menuitem" @click="nb.dirMenu = false">
              <FolderTree class="ic" /><span class="m-t"><span class="mono">{{ br.nbDirLabel }}</span><span class="m-s">{{ t('默认目录') }}</span></span><Check class="ic menu-check" />
            </button>
            <div class="m-sep" />
            <button type="button" class="side-menu-item" role="menuitem" @click="nb.dirMenu = false; nb.browse = 'dir'">
              <FolderTree class="ic" /><span class="m-t">{{ t('从仓库里选…') }}</span>
            </button>
          </div>
          <div v-if="nb.browse === 'dir'" class="nd-pop wide below-name"><RepoBrowse :root="rootUrl" @pick="br.setDir($event)" /></div>
        </div>
      </div>
      <div class="fld">
        <label for="nb-msg">{{ t('说明') }}</label>
        <input id="nb-msg" class="inp" type="text" :value="br.nbMessage" :disabled="running" @input="onMsg" @keydown.enter.prevent="br.createNew()" />
      </div>
      <button v-if="showSwitch" type="button" :class="['opt', { dis: !br.nbCanSwitch || running }]" role="checkbox" :aria-checked="nb.switchAfter && br.nbCanSwitch" :disabled="!br.nbCanSwitch || running" @click="nb.switchAfter = !nb.switchAfter">
        <span :class="['cb', { on: nb.switchAfter && br.nbCanSwitch, dis: !br.nbCanSwitch }]"><Check v-if="nb.switchAfter && br.nbCanSwitch" class="ic inv xs" /></span>
        <span>{{ t('创建后切换到这个分支') }}<small>{{ br.nbCanSwitch ? t("工作副本里的改动会跟着带过去，切换前存快照") : t("有冲突没解决，先处理冲突才能切换") }}</small></span>
      </button>
      <div v-if="br.hasLocal" class="note">
        <Info class="ic" />
        <span>
          <T v-if="nb.kind === 'tag'" k="工作副本里有 {n} 个未提交的改动。新标签从服务器上的 {src} {rev} 复制，{excluded}。" :params="{ n: br.localCount, src: nb.srcName, rev: revText }"><template #excluded><b>{{ t('不包含这些改动') }}</b></template></T><T v-else k="工作副本里有 {n} 个未提交的改动。新分支从服务器上的 {src} {rev} 复制，{excluded}。" :params="{ n: br.localCount, src: nb.srcName, rev: revText }"><template #excluded><b>{{ t('不包含这些改动') }}</b></template></T>
          <template v-if="nb.switchAfter && br.nbCanSwitch && nb.kind === 'branch'">{{ t('切过去后它们会跟着带到新分支，仍是未提交的改动。') }}</template>
        </span>
      </div>
      <div v-if="nb.err" class="note red" role="alert">
        <CircleAlert class="ic" />
        <span>{{ nb.err }}<span v-if="nb.raw" class="mono selectable" style="display: block; margin-top: 2px; font-size: 11px; overflow-wrap: anywhere">{{ nb.raw }}</span></span>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" :disabled="running" @click="br.closeNew()">{{ t('取消') }}</Btn>
      <Btn variant="primary" :loading="running" :disabled="!br.nbCanSubmit" @click="br.createNew()">{{ running ? t("正在创建…") : submitLabel }}</Btn>
    </template>
  </Dialog>
</template>
