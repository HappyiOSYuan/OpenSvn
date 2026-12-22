<script setup lang="ts">
import { t } from "../../i18n";
import { Archive, Check, ChevronLeft, CircleAlert, FolderGit2, Files, GitBranch, GitBranchPlus, Info, Merge, Search, Tag } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch, type Component } from "vue";
import type { BranchItem } from "../../api/types";
import { useBranchStore, goto } from "../../stores/branch";
import { useMergeStore } from "../../stores/merge";
import { monthDay, refOf } from "../../utils/branch";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/branch.css";

/**
 * 分支菜单（branches handoff 2.2、2.3）：搜索、主干 / 分支 / 标签列表；点一行在菜单里换一步成切换确认。
 * ↑ ↓ 移动高亮（循环），Enter 进入切换确认（当前行 = 关闭），Esc 关闭；确认这一步 Esc = 返回，Enter = 主按钮。
 */
const br = useBranchStore();
const mg = useMergeStore();
const m = br.menu;
const root = ref<HTMLElement | null>(null);
const search = ref<HTMLInputElement | null>(null);

const ICON: Record<string, Component> = { trunk: FolderGit2, branch: GitBranch, tag: Tag };
const prefix = (b: BranchItem) => (b.kind === "branch" ? "branches/" : b.kind === "tag" ? "tags/" : "");
const idxOf = (b: BranchItem) => br.flat.findIndex((x) => x.url === b.url);
const style = computed(() => ({
  left: `${m.left}px`,
  width: `${m.width}px`,
  ...(m.place === "above" ? { bottom: `${m.bottom}px`, top: "auto" } : { top: `${m.top}px` }),
}));
const title = computed(() => (m.mode === "history" ? t("查看哪个分支的历史") : ""));

// ---- 切换确认 ----
const tgt = computed(() => m.target);
const to = computed(() => (tgt.value ? refOf(tgt.value.url) : null));
const from = computed(() => br.cur);
const stepTitle = computed(() => (to.value?.kind === "trunk" ? t("切换主干") : to.value?.kind === "tag" ? t("切换标签") : t("切换分支")));
const revOptions = computed(() => [
  { value: "head" as const, label: headRev.value ? t("最新 r{rev}", { rev: headRev.value }) : t("最新") },
  { value: "rev" as const, label: t("指定版本") },
]);
const headRev = computed(() => br.head ?? tgt.value?.rev ?? null);
const toRevText = computed(() => (m.revMode === "rev" && m.rev ? `r${m.rev}` : headRev.value ? `r${headRev.value}` : ""));
const revBad = computed(() => m.revMode === "rev" && !/^\d+$/.test(m.rev));
const conflicts = computed(() => br.conflictCount);
const canGo = computed(() => conflicts.value === 0 && !revBad.value && !br.switching);
function setRev(e: Event) {
  const el = e.target as HTMLInputElement;
  m.rev = el.value.replace(/\D/g, "");
  el.value = m.rev;
  m.revErr = "";
}
function resolve() {
  br.closeMenu();
  goto("/conflict");
}

// ---- 键盘与关闭 ----
function onKey(e: KeyboardEvent) {
  if (!m.open) return;
  if (document.querySelector(".dlg-root")) return;
  if (e.key === "Escape") {
    e.stopPropagation();
    if (m.step === "confirm") br.backToList();
    else br.closeMenu();
    return;
  }
  if (m.step === "confirm") {
    if (e.key === "Enter" && canGo.value && !(e.target as HTMLElement).closest("button")) {
      e.preventDefault();
      void br.confirmSwitch();
    }
    return;
  }
  const n = br.flat.length;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    if (!n) return;
    m.hi = (m.hi + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
    void nextTick(() => root.value?.querySelector(".br-r.hi")?.scrollIntoView({ block: "nearest" }));
  } else if (e.key === "Enter" && !(e.target as HTMLElement).closest("button")) {
    e.preventDefault();
    const b = br.flat[m.hi];
    if (b) br.pick(b);
  }
}
function onDown(e: MouseEvent) {
  const el = e.target as HTMLElement;
  if (root.value?.contains(el) || el.closest("[data-br-chip], .br-lk, .pod")) return;
  br.closeMenu();
}
watch(
  () => m.open,
  async (o) => {
    if (o) {
      document.addEventListener("keydown", onKey, true);
      document.addEventListener("mousedown", onDown, true);
      window.addEventListener("blur", br.closeMenu);
      await nextTick();
      search.value?.focus();
    } else {
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("blur", br.closeMenu);
    }
  },
  { immediate: true },
);
watch(
  () => m.step,
  async (s) => {
    await nextTick();
    if (s === "list") search.value?.focus();
    else root.value?.focus();
  },
);
onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKey, true);
  document.removeEventListener("mousedown", onDown, true);
  window.removeEventListener("blur", br.closeMenu);
});

function newBranch() {
  br.openNew("branch");
}
function mergeHere() {
  void mg.openPanel();
  br.closeMenu();
}
const mergeSub = computed(() => (from.value.kind === "trunk" ? t("把分支的改动合并回来") : t("从 trunk 同步，或挑几个版本")));
</script>

<template>
  <Teleport to="body">
    <Transition name="pop">
      <div
        v-if="m.open"
        ref="root"
        :class="['menu-pop', 'ctx-menu', 'brp', { up: m.place === 'above' }]"
        :style="style"
        role="dialog"
        :aria-label="m.step === 'confirm' ? stepTitle : t('分支和标签')"
        tabindex="-1"
      >
        <Transition :name="m.dir === 'back' ? 'brp-step-back' : 'brp-step-fwd'">
          <!-- 切换确认 -->
          <div v-if="m.step === 'confirm' && t && to" key="confirm" class="brs">
            <div class="brs-h">
              <Btn variant="ghost" size="sm" icon :aria-label="t('返回')" @click="br.backToList()"><ChevronLeft /></Btn>
              <b>{{ stepTitle }}</b><span class="mono">svn switch</span>
            </div>
            <div class="route">
              <div class="rt">
                <span :class="['br-tile', { tag: from.kind === 'tag' }]"><component :is="ICON[from.kind === 'other' ? 'branch' : from.kind]" /></span>
                <span class="br-n"><span v-if="from.pre" class="pre">{{ from.pre }}</span>{{ from.name }}</span>
                <span class="br-rv">r{{ br.curRev ?? "" }}</span>
              </div>
              <div class="via"><i />{{ t('切换到') }}</div>
              <div class="rt to">
                <span :class="['br-tile', { tag: to.kind === 'tag' }]"><component :is="ICON[to.kind === 'other' ? 'branch' : to.kind]" /></span>
                <span class="br-n"><span v-if="to.pre" class="pre">{{ to.pre }}</span>{{ to.name }}</span>
                <span class="br-rv">{{ toRevText }}</span>
              </div>
            </div>
            <div class="brs-row">
              <span class="lab">{{ t('版本') }}</span>
              <Seg :options="revOptions" :model-value="m.revMode" @update:model-value="m.revMode = $event" />
              <label v-if="m.revMode === 'rev'" class="inp-s">r<input :value="m.rev" inputmode="numeric" :placeholder="t('版本号')" :aria-label="t('指定版本')" @input="setRev" /></label>
            </div>
            <div v-if="m.revErr" class="brs-fe" role="alert"><CircleAlert class="ic" />{{ m.revErr }}</div>
            <div v-if="conflicts" class="note red" role="alert">
              <CircleAlert class="ic" />
              <span>
                {{ t('有 {conflicts} 个文件处于冲突状态，要先解决才能切换。svn 切换时会跳过冲突的文件，工作副本会停在两个分支之间。', { conflicts }) }}
                <Btn variant="out" size="xs" @click="resolve">{{ t('去解决') }}</Btn>
              </span>
            </div>
            <div v-else-if="br.hasLocal" class="note">
              <Files class="ic" />
              <span>{{ t('{localCount} 个本地改动会带到 {name}，仍是未提交的改动。{name} 也改过同一处的话，会出现冲突。', { localCount: br.localCount, name: to.name }) }}</span>
            </div>
            <div v-if="to.kind === 'tag'" class="note">
              <Tag class="ic" />
              <span>{{ t('标签是发布时留下的快照，切换过去适合查看、打包或复现问题。在标签上提交会改掉这个快照。') }}</span>
            </div>
            <div v-if="!conflicts" class="note info">
              <Archive class="ic" />
              <span v-if="br.hasLocal">{{ t('切换前会把这 {localCount} 个文件存为快照，可以在时光机里撤销这次切换。', { localCount: br.localCount }) }}</span>
              <span v-else>{{ t('切换前会记下现在的位置（{name} r{rev}），可以在时光机里撤销这次切换。', { name: from.name, rev: br.curRev ?? "" }) }}</span>
            </div>
            <div class="brs-f">
              <Btn variant="out" @click="br.backToList()">{{ t('返回') }}</Btn>
              <Btn variant="primary" :disabled="!canGo || m.checking" @click="br.confirmSwitch()">
                <component :is="ICON[to.kind === 'other' ? 'branch' : to.kind]" class="ic" />{{ t('切换到 {name}', { name: to.name }) }}
              </Btn>
            </div>
          </div>

          <!-- 列表 -->
          <div v-else key="list">
            <div v-if="title" class="m-h">{{ title }}</div>
            <label class="field-in">
              <Search class="ic sm" aria-hidden="true" />
              <input ref="search" v-model="m.q" type="text" :placeholder="t('搜索分支或标签')" :aria-label="t('搜索分支或标签')" />
            </label>

            <div v-if="br.phase === 'loading' || br.phase === 'idle'" class="brp-list" role="status" :aria-label="t('正在读取仓库里的分支')">
              <template v-for="(g, gi) in [1, 3, 2]" :key="gi">
                <div v-if="gi" class="m-h br-sk-h"><Skeleton :w="36" :h="9" /></div>
                <div v-for="i in g" :key="`${gi}${i}`" class="br-r sk-r" aria-hidden="true">
                  <Skeleton class="sk-tile" :w="24" :h="24" />
                  <span class="br-t"><span class="br-sk-n"><Skeleton :w="`${[96, 120, 80, 108, 90, 112][(gi * 2 + i) % 6]}px`" :h="12" /></span><span class="br-sk-m"><Skeleton :w="`${[70, 84, 64, 76, 60, 72][(gi + i) % 6]}px`" :h="9" class="soft" /></span></span>
                  <Skeleton class="soft" :w="34" :h="10" />
                </div>
              </template>
            </div>

            <div v-else-if="br.phase === 'error'" class="br-err" role="alert">
              <div class="ic-box red"><CircleAlert /></div>
              <b>{{ t('没能读取分支列表') }}</b>
              <p>{{ t('工作副本没有变化。可以检查网络后重试。') }}</p>
              <div class="raw">{{ br.loadError }}</div>
              <Btn variant="out" size="sm" @click="br.loadRepo(true)">{{ t('重试') }}</Btn>
            </div>

            <div v-else class="brp-list" role="listbox" :aria-label="t('分支和标签')">
              <template v-if="br.flat.length">
                <button
                  v-for="b in br.groups.trunk"
                  :key="b.url"
                  type="button"
                  :class="['br-r', { cur: br.isCurrent(b) && m.mode === 'switch', hi: idxOf(b) === m.hi }]"
                  role="option"
                  :aria-selected="idxOf(b) === m.hi"
                  :aria-current="br.isCurrent(b) || undefined"
                  @mousemove="m.hi = idxOf(b)"
                  @click="br.pick(b)"
                >
                  <span class="br-tile"><FolderGit2 /></span>
                  <span class="br-t">
                    <span class="br-n">trunk</span>
                    <span class="br-m"><template v-if="br.isCurrent(b)">{{ t('当前工作副本') }}<span class="mono">r{{ br.curRev }}</span></template><template v-else>{{ b.author }}<span>{{ monthDay(b.date) }}</span></template></span>
                  </span>
                  <Check v-if="br.isCurrent(b) && m.mode === 'switch'" class="m-ck" /><span v-else class="br-rv">r{{ b.rev }}</span>
                </button>

                <div v-if="br.groups.branches.length" class="m-h">{{ t('分支') }}<span class="ct">{{ br.groups.branches.length }}</span></div>
                <button
                  v-for="b in br.groups.branches"
                  :key="b.url"
                  type="button"
                  :class="['br-r', { cur: br.isCurrent(b) && m.mode === 'switch', hi: idxOf(b) === m.hi }]"
                  role="option"
                  :aria-selected="idxOf(b) === m.hi"
                  :aria-current="br.isCurrent(b) || undefined"
                  @mousemove="m.hi = idxOf(b)"
                  @click="br.pick(b)"
                >
                  <span class="br-tile"><GitBranch /></span>
                  <span class="br-t">
                    <span class="br-n"><span class="pre">{{ prefix(b) }}</span>{{ b.name }}</span>
                    <span class="br-m">
                      <template v-if="br.isCurrent(b)">{{ t('当前工作副本') }}<span class="mono">r{{ br.curRev }}</span></template>
                      <template v-else>{{ b.author }}<span>{{ monthDay(b.date) }}</span><span v-if="br.otherWcsOf(b).length">{{ t('另一个工作副本在这里') }}</span></template>
                    </span>
                  </span>
                  <Check v-if="br.isCurrent(b) && m.mode === 'switch'" class="m-ck" /><span v-else class="br-rv">r{{ b.rev }}</span>
                </button>

                <div v-if="br.groups.tags.length" class="m-h">{{ t('标签') }}<span class="ct">{{ br.groups.tagTotal }}</span></div>
                <button
                  v-for="b in br.groups.tags"
                  :key="b.url"
                  type="button"
                  :class="['br-r', { cur: br.isCurrent(b) && m.mode === 'switch', hi: idxOf(b) === m.hi }]"
                  role="option"
                  :aria-selected="idxOf(b) === m.hi"
                  :aria-current="br.isCurrent(b) || undefined"
                  @mousemove="m.hi = idxOf(b)"
                  @click="br.pick(b)"
                >
                  <span class="br-tile tag"><Tag /></span>
                  <span class="br-t">
                    <span class="br-n"><span class="pre">{{ prefix(b) }}</span>{{ b.name }}</span>
                    <span class="br-m">
                      <template v-if="br.isCurrent(b)">{{ t('当前工作副本') }}<span class="mono">r{{ br.curRev }}</span></template>
                      <template v-else>{{ b.author }}<span>{{ monthDay(b.date) }}</span><span v-if="br.otherWcsOf(b).length">{{ t('另一个工作副本在这里') }}</span></template>
                    </span>
                  </span>
                  <Check v-if="br.isCurrent(b) && m.mode === 'switch'" class="m-ck" /><span v-else class="br-rv">r{{ b.rev }}</span>
                </button>
                <button v-if="br.groups.hiddenTags > 0" type="button" class="br-more" @click="m.allTags = true">{{ t('显示全部 {tagTotal} 个标签', { tagTotal: br.groups.tagTotal }) }}</button>
              </template>
              <div v-else-if="m.q.trim()" class="br-none">{{ t('没有叫「{trim}」的分支或标签', { trim: m.q.trim() }) }}</div>
              <div v-else class="br-none">{{ t('这个仓库里还没有分支或标签') }}</div>

              <div v-if="br.repo && !br.repo.has_branches_dir && !m.q.trim()" class="br-note">
                <Info />
                <span>{{ t('这个仓库没有 branches 目录。新建分支时可以选放在哪里。') }}</span>
              </div>
            </div>

            <template v-if="m.mode === 'switch' && (br.phase === 'ready' || br.phase === 'error')">
              <div class="m-sep" />
              <button type="button" class="side-menu-item" role="menuitem" @click="newBranch">
                <GitBranchPlus class="ic" />
                <span class="m-t">{{ t('新建分支或标签…') }}<span class="m-s">{{ t('从 {full} 复制，在服务器上完成', { full: from.full }) }}</span></span>
              </button>
              <button type="button" class="side-menu-item" role="menuitem" @click="mergeHere">
                <Merge class="ic" />
                <span class="m-t">{{ t('合并到 {name}…', { name: from.name }) }}<span class="m-s">{{ mergeSub }}</span></span>
              </button>
              <div class="brp-keys"><span>{{ t('↑ ↓ 选择') }}</span><span>{{ t('Enter 切换') }}</span><span>{{ t('Esc 关闭') }}</span></div>
            </template>
          </div>
        </Transition>
      </div>
    </Transition>
  </Teleport>
</template>
