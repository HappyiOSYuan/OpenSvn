<script setup lang="ts">
import { t, clauses } from "../../i18n";
import { Check, ChevronDown, ChevronUp, CircleAlert, CircleCheck, Pencil, RotateCcw, SquareArrowOutUpRight } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { ResolveAccept } from "../../api/types";
import { useConflictStore } from "../../stores/conflict";
import { useDpStore } from "../../stores/diffplus";
import { usePodStore } from "../../stores/pod";
import { lineBases, plat, resultLines, segEllipsis, type BlockMode } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import CfFail from "./CfFail.vue";
import CfLines from "./CfLines.vue";
import ExtMergeCard from "./ExtMergeCard.vue";
import MergeToolButton from "./MergeToolButton.vue";
import ConflictConfirm from "./ConflictConfirm.vue";

const props = defineProps<{ path: string; file: string; name: string; dir: string }>();

const cf = useConflictStore();
const dp = useDpStore();
const pod = usePodStore();
const st = computed(() => cf.get(props.path, props.file)!);
const detail = computed(() => st.value.detail!);
const blocks = computed(() => detail.value.blocks);
const n = computed(() => blocks.value.length);
const bases = computed(() => lineBases(blocks.value));
const server = computed(() => cf.serverOf(props.path, props.file, detail.value.right_revision));
const right = computed(() => detail.value.right_revision);
const left = computed(() => detail.value.left_revision);
const chosen = computed(() => cf.chosenCount(st.value));
const saving = computed(() => st.value.save === "saving");
const failed = computed(() => st.value.save === "failed");
const editing = computed(() => st.value.editing);
const ready = computed(() => cf.allChosen(st.value));
const hasProp = computed(() => detail.value.kinds.includes("property"));

// ---- 外部工具：三方合并 ----
const merge = computed(() => dp.merges[dp.mergeKey(props.path, props.file)] ?? null);
const askExt = ref<string | null | undefined>(undefined);
function extStart(tool: string | null) {
  if (chosen.value > 0 && !merge.value) {
    askExt.value = tool;
    return;
  }
  void dp.startMerge(props.path, props.file, { left: left.value ?? null, right: right.value ?? null }, tool);
}
function extConfirmed() {
  const t = askExt.value ?? null;
  askExt.value = undefined;
  void dp.startMerge(props.path, props.file, { left: left.value ?? null, right: right.value ?? null }, t);
}
const extNo = computed(() => dp.mergeId !== "none" && !dp.mergeCanDo);
const extNoName = computed(() => (dp.mergeId === "custom" ? t("自定义命令") : (dp.toolById(dp.mergeId)?.name ?? t("这个工具"))));
const extMenuLabel = computed(() => (dp.mergeName ? t("用 {mergeName} 解决…", { mergeName: dp.mergeName }) : t("用外部工具解决…")));

const theirsWho = computed(() => {
  const r = right.value;
  const who = server.value?.author;
  return r == null ? "" : who ? clauses([`r${r}`, who]) : `r${r}`;
});
/** "第 42 行" / "第 57 至 58 行" / "第 42 行之前"。 */
function loc(start: number, count: number): string {
  if (count <= 0) return t("第 {start} 行之前", { start });
  return count === 1 ? t("第 {start} 行", { start }) : t("第 {start} 至 {n} 行", { start, n: start + count - 1 });
}
const blockLoc = (i: number) => loc(startOf(i, "mine"), Math.max(blocks.value[i].mine.length, blocks.value[i].theirs.length));

function modeTitle(mode: BlockMode, lines: number, start: number): string {
  const range = loc(start, lines);
  switch (mode) {
    case "mine":
      return t("用我的（{range}）", { range });
    case "theirs":
      return theirsWho.value ? t("用服务器的（{who}，{range}）", { who: theirsWho.value, range }) : t("用服务器的（{range}）", { range });
    case "both":
      return t("两边都留（我的在前，{range}）", { range });
    default:
      return t("手动编辑（{range}）", { range });
  }
}

// ---- 滚动到当前块（300ms，ease-in-out 二次；减弱动态效果时直接跳） ----
const bodyEl = ref<HTMLElement | null>(null);
const reduced = () => document.documentElement.classList.contains("rm") || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
let raf = 0;
function scrollTo(box: HTMLElement, to: number) {
  window.cancelAnimationFrame(raf);
  if (reduced()) {
    box.scrollTop = to;
    return;
  }
  const from = box.scrollTop;
  const t0 = performance.now();
  const step = (t: number) => {
    const p = Math.min(1, (t - t0) / 300);
    const e = p < 0.5 ? 2 * p * p : 1 - Math.pow(-2 * p + 2, 2) / 2;
    box.scrollTop = from + (to - from) * e;
    if (p < 1) raf = window.requestAnimationFrame(step);
  };
  raf = window.requestAnimationFrame(step);
}
function reveal(i: number) {
  void nextTick(() => {
    const box = bodyEl.value;
    const el = box?.querySelector<HTMLElement>(`[data-blk="${i}"]`);
    if (!box || !el) return;
    const top = el.offsetTop;
    const bottom = top + el.offsetHeight;
    const viewBottom = box.scrollTop + box.clientHeight - 70; // 底部让出状态舱
    if (top - 12 < box.scrollTop) scrollTo(box, Math.max(0, top - 12));
    else if (bottom > viewBottom) scrollTo(box, Math.max(0, Math.min(top - 12, bottom - box.clientHeight + 90)));
  });
}
watch(
  () => st.value.current,
  (i) => reveal(i),
);
onBeforeUnmount(() => window.cancelAnimationFrame(raf));

function go(delta: number) {
  cf.goBlock(st.value, delta);
}

// ---- 选择：未选侧先收窄 220ms，再收成结果 ----
const collapsing = ref<{ i: number; mode: "mine" | "theirs" | "both" } | null>(null);
let collapseTimer = 0;
function pick(i: number, mode: "mine" | "theirs" | "both") {
  if (saving.value || editing.value || collapsing.value) return;
  const target = st.value;
  if (reduced()) {
    cf.choose(target, i, mode);
    return;
  }
  collapsing.value = { i, mode };
  collapseTimer = window.setTimeout(() => {
    collapsing.value = null;
    cf.choose(target, i, mode);
  }, 220);
}
onBeforeUnmount(() => window.clearTimeout(collapseTimer));

// ---- manual editor ----
const editorEl = ref<HTMLTextAreaElement | null>(null);
function startEdit(i: number) {
  cf.beginEdit(st.value, i);
  void nextTick(() => {
    editorEl.value?.focus();
    const len = editorEl.value?.value.length ?? 0;
    editorEl.value?.setSelectionRange(len, len);
    reveal(i);
  });
}
function onEditorKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    cf.cancelEdit(st.value);
  } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    e.stopPropagation();
    cf.finishEdit(st.value);
  }
}
function onEditorInput(e: Event) {
  if (st.value.editing) st.value.editing.text = (e.target as HTMLTextAreaElement).value;
}
const editLines = computed(() => (editing.value ? Math.max(1, editing.value.text.split("\n").length) : 1));

// ---- whole-file menu ----
const menuOpen = ref(false);
const menuIdx = ref(0);
const menuEl = ref<HTMLElement | null>(null);
interface MenuItem {
  id: "ext" | "mine-conflict" | "theirs-conflict" | "mine-full" | "theirs-full" | "base";
  title: string;
  sub: string;
  danger?: boolean;
  group?: string;
}
const menuItems = computed<MenuItem[]>(() => [
  { id: "ext", title: extMenuLabel.value, sub: extNo.value ? t("{n} 不支持三方合并", { n: extNoName.value }) : t("三方合并，改完回来标记已解决") },
  { id: "mine-conflict", title: t("冲突块全用我的"), sub: t("块外 svn 已自动合并的改动保留"), group: t("只动冲突块") },
  { id: "theirs-conflict", title: t("冲突块全用服务器的"), sub: t("块外 svn 已自动合并的改动保留") },
  { id: "mine-full", title: t("整个文件用我的"), sub: t("需确认"), danger: true, group: t("整个文件替换") },
  { id: "theirs-full", title: t("整个文件用服务器的"), sub: t("需确认"), danger: true },
  ...(left.value != null ? [{ id: "base", title: t("回到基础版本 r{n}", { n: left.value }), sub: t("需确认"), danger: true } as MenuItem] : []),
]);
const menuDisabled = computed(() => saving.value || !!editing.value);
function toggleMenu() {
  if (menuDisabled.value) return;
  menuOpen.value = !menuOpen.value;
  menuIdx.value = 0;
  if (menuOpen.value) void nextTick(() => menuEl.value?.focus());
}
function closeMenu() {
  menuOpen.value = false;
}
function onMenuKey(e: KeyboardEvent) {
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    e.stopPropagation();
    const len = menuItems.value.length;
    menuIdx.value = (menuIdx.value + (e.key === "ArrowDown" ? 1 : -1) + len) % len;
  } else if (e.key === "Enter") {
    e.preventDefault();
    e.stopPropagation();
    runMenu(menuItems.value[menuIdx.value]);
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    closeMenu();
  }
}
function onDocDown(e: MouseEvent) {
  if (!menuOpen.value) return;
  const t = e.target as HTMLElement;
  if (t.closest(".menu-pop") || t.closest(".cf-menu-btn")) return;
  menuOpen.value = false;
}
document.addEventListener("mousedown", onDocDown, true);
onBeforeUnmount(() => document.removeEventListener("mousedown", onDocDown, true));

// ---- whole-file confirmations ----
const overwrite = ref<null | "mine" | "theirs">(null);
const whole = ref<null | "mine-full" | "theirs-full" | "base">(null);

function runMenu(item: MenuItem) {
  closeMenu();
  if (item.id === "ext") {
    if (extNo.value) return;
    if (dp.mergeName) extStart(null);
    else dp.mergePop = true;
    return;
  }
  if (item.id === "mine-full" || item.id === "theirs-full" || item.id === "base") {
    whole.value = item.id;
    return;
  }
  const side = item.id === "mine-conflict" ? "mine" : "theirs";
  if (!detail.value.editable) {
    void cf.resolveWhole(props.path, props.file, item.id as ResolveAccept);
    return;
  }
  if (chosen.value > 0 || editing.value) overwrite.value = side;
  else cf.fillAll(st.value, side);
}
function confirmOverwrite() {
  if (overwrite.value) cf.fillAll(st.value, overwrite.value);
  overwrite.value = null;
}

/** `inBlocks`: the wording for the dialog that replaces the file with mine. */
const stagedText = (inBlocks: boolean) => {
  const idx = st.value.sel.map((s, i) => (s.mode !== "pending" ? i + 1 : 0)).filter(Boolean);
  if (!idx.length) return "";
  const what = inBlocks ? t("在冲突块里手动调整或暂存的") : t("暂存的");
  return idx.length === 1 ? t("你刚才{what}第 {n} 处选择结果", { what, n: idx[0] }) : t("你刚才{what} {n} 处选择结果", { what, n: idx.length });
};
const wholeText = computed(() => {
  const r = right.value != null ? `r${right.value}` : t("服务器版本");
  const b = left.value != null ? `r${left.value}` : t("基础版本");
  const where = n.value ? t("该文件 {n} 处冲突块里", { n: n.value }) : t("该文件冲突块里");
  const extra = stagedText(whole.value === "mine-full");
  switch (whole.value) {
    case "theirs-full":
      return {
        title: t("用服务器版本覆盖整个文件？"),
        desc: t("「整个文件用服务器的」会直接以服务器 {r} 覆盖本地文件并标记已解决：", { r }),
        lossTitle: plat(t("以下本地改动将被覆盖（你的版本会先移到回收站，可从中找回）")),
        loss: [t("{where}你的全部本地修改", { where }), t("冲突块外已被 svn 自动合并的本地改动（如有）"), ...(extra ? [extra] : [])],
        tip: t("如想保留冲突块之外的本地修改，请点「取消」，改用「冲突块全用服务器的」。"),
        label: t("确认覆盖整个文件"),
      };
    case "mine-full":
      return {
        title: t("用我的版本覆盖整个文件？"),
        desc: t("「整个文件用我的」会直接以你的本地文件覆盖工作副本并标记已解决："),
        lossTitle: t("以下服务器改动将被本次丢弃（仍保留在服务器历史 {r} 中，之后可再取回）", { r }),
        loss: [t("{where}服务器 {r} 的全部修改", { where, r }), t("冲突块外原本已被 svn 自动合并的服务器本次改动"), ...(extra ? [extra] : [])],
        tip: t("如想保留冲突块之外服务器已自动合并的改动，请点「取消」，改用「冲突块全用我的」。"),
        label: t("确认用我的覆盖整个文件"),
      };
    default:
      return {
        title: t("放弃两边改动并回到基础版本 {b}？", { b }),
        desc: t("「回到基础版本」会把整个文件恢复为更新前的共同版本 {b} 并标记已解决：", { b }),
        lossTitle: plat(t("以下两边改动都将被放弃（你的版本会先移到回收站，服务器改动仍保留在 {r} 历史中）", { r })),
        loss: [t("你在这个文件里的全部本地改动（包括冲突块内与冲突块外）"), t("服务器在 {r} 对这个文件的全部改动", { r }), ...(extra ? [t("你刚才暂存的选择与手动编辑内容")] : [])],
        tip: t("如果只想保留其中一方的改动，请点「取消」，逐块选择或使用其他处理方式。"),
        label: t("确认回到基础版本"),
      };
  }
});
const WHOLE_NOTE = computed(() => t("覆盖前也会把你的版本存为快照，之后可以在工作区顶栏「时光机」里恢复。"));
async function confirmWhole(skip = false) {
  const accept = whole.value;
  if (!accept) return;
  await cf.resolveWhole(props.path, props.file, accept, skip);
  // 快照没存好时对话框留着，显示红条和「不存快照，仍要覆盖」
  if (!st.value?.snapFail) whole.value = null;
}

// ---- save ----
function save() {
  void cf.saveBlocks(props.path, props.file);
}
function reopen() {
  void cf.load(props.path, props.file, true);
}

// ---- keyboard（冲突页：J / K 下一处 / 上一处，1 / 2 / 3 选择，E 手动编辑，Cmd/Ctrl+S 保存；输入框聚焦时不响应） ----
const root = ref<HTMLElement | null>(null);
function onKey(e: KeyboardEvent) {
  if (!root.value?.isConnected || pod.overlays > 0 || saving.value || menuOpen.value) return;
  const t = e.target as HTMLElement | null;
  if (t && (t.tagName === "TEXTAREA" || t.tagName === "INPUT" || t.isContentEditable)) return;
  const mod = e.metaKey || e.ctrlKey;
  const k = e.key.toLowerCase();
  if (mod && k === "s") {
    e.preventDefault();
    if (ready.value) save();
    return;
  }
  if (mod || e.altKey) {
    if (e.altKey && !mod && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      go(e.key === "ArrowUp" ? -1 : 1);
    }
    return;
  }
  if (e.key === "F7") {
    e.preventDefault();
    go(e.shiftKey ? -1 : 1);
    return;
  }
  if (editing.value || !n.value || collapsing.value) return;
  if (k === "j") {
    e.preventDefault();
    go(1);
    return;
  }
  if (k === "k") {
    e.preventDefault();
    go(-1);
    return;
  }
  const i = st.value.current;
  const sel = st.value.sel[i];
  if (!sel) return;
  if (sel.mode === "pending" && (k === "1" || k === "2" || k === "3")) {
    e.preventDefault();
    pick(i, k === "1" ? "mine" : k === "2" ? "theirs" : "both");
  } else if (k === "e") {
    e.preventDefault();
    startEdit(i);
  } else if (k === "b" && sel.mode === "pending" && blocks.value[i].base) {
    e.preventDefault();
    cf.toggleBase(st.value, i);
  }
}
onMounted(() => document.addEventListener("keydown", onKey));
onBeforeUnmount(() => document.removeEventListener("keydown", onKey));

const dirShort = computed(() => (props.dir ? `\u200E${segEllipsis(props.dir, 48)}\u200E` : t("工作副本根目录")));

/** Context lines shown around a block. */
const ctxBefore = (i: number, k: number) => blocks.value[i].before.slice(-k);
const startOf = (i: number, side: "mine" | "theirs" | "base") => bases.value[i][side];
const RES_MAX = 3;
const resOf = (i: number) => resultLines(blocks.value[i], st.value.sel[i].mode, st.value.sel[i].text);
</script>

<template>
  <div ref="root" class="cf-fill cf-text">
    <div class="cf-dh">
      <span class="badge C" :aria-label="t('冲突')">C</span>
      <div class="cf-dt">
        <div class="fn trunc">{{ name }}</div>
        <div class="fp trunc" :title="file">{{ dirShort }}</div>
      </div>
      <div v-if="n > 1" class="cf-hnav">
        <Btn variant="ghost" size="xs" icon :aria-label="t('上一处冲突')" :title="t('上一处（K）')" :disabled="st.current <= 0 || !!editing" @click="go(-1)"><ChevronUp /></Btn>
        <span class="mono">{{ t('第 {n} / {n2} 处', { n: st.current + 1, n2: n }) }}</span>
        <Btn variant="ghost" size="xs" icon :aria-label="t('下一处冲突')" :title="t('下一处（J）')" :disabled="st.current >= n - 1 || !!editing" @click="go(1)"><ChevronDown /></Btn>
      </div>
      <span v-else-if="n === 1" class="tag neu">{{ t('共 1 处冲突') }}</span>
      <div v-if="n > 0" class="cf-prog-w">
        <span>{{ t('已选', { ctx: 'count' }) }} <b>{{ chosen }} / {{ n }}</b></span>
        <div class="cf-prog"><i :style="{ width: `${(chosen / n) * 100}%` }" /></div>
      </div>
      <MergeToolButton :disabled="saving || !!editing || !!merge" @start="extStart" />
      <Btn class="cf-reset" variant="out" size="sm" :title="t('重置选择')" :disabled="saving || !!editing || chosen === 0" @click="cf.resetAll(st)"><RotateCcw class="ic" /><span class="lbl">{{ t('重置选择') }}</span></Btn>
      <div class="cf-menu-wrap">
        <Btn class="cf-menu-btn" variant="out" size="sm" :on="menuOpen" :disabled="menuDisabled" aria-haspopup="menu" :aria-expanded="menuOpen" @click="toggleMenu">
          {{ t('整文件处理') }}<component :is="menuOpen ? ChevronUp : ChevronDown" class="ic" />
        </Btn>
        <Transition name="pop">
          <div v-if="menuOpen" ref="menuEl" class="menu-pop" role="menu" tabindex="-1" @keydown="onMenuKey">
            <template v-for="(m, i) in menuItems" :key="m.id">
              <div v-if="m.id === 'mine-full' || (i === 1 && menuItems[0].id === 'ext')" class="m-sep" />
              <div v-if="m.group" class="m-h">{{ m.group }}</div>
              <button type="button" role="menuitem" :class="['side-menu-item dd-item', { red: m.danger, hl: menuIdx === i }]" @mouseenter="menuIdx = i" @click="runMenu(m)">
                <span class="m-t"><span class="m-tt">{{ m.title }}</span><span class="m-s">{{ m.sub }}</span></span>
              </button>
            </template>
          </div>
        </Transition>
      </div>
    </div>

    <CfFail
      v-if="failed"
      :title="st.stale ? t('文件在外部被修改过，你的选择无法写回') : n ? t('标记已解决失败，文件仍处于冲突状态，下方 {n} 处选择已完整保留', { n }) : t('标记已解决失败，文件仍处于冲突状态，请重试')"
      :raw="st.saveError"
      :stale="st.stale"
      :can-retry="ready"
      @retry="save"
      @reopen="reopen"
      @close="st.save = 'idle'"
    />

    <ExtMergeCard v-if="merge" :wc-path="path" :file="file" @again="dp.startMerge(path, file, { left: left ?? null, right: right ?? null })" @leave="dp.leaveMerge(path, file)" />
    <div v-else ref="bodyEl" :class="['cf-chunks', { locked: saving }]">
      <div v-if="hasProp" class="cf-note"><CircleAlert class="ic" /><span>{{ t('这个文件同时有属性冲突，保存并标记已解决时会一并标记，并保留你本地的属性值。') }}</span></div>
      <div v-if="!detail.editable" class="state-box compact">
        <div class="state-ic warn"><CircleAlert class="ic" /></div>
        <h3 class="state-title">{{ t('这个文件不能逐块处理') }}</h3>
        <p class="state-desc">{{ t('文件不是 UTF-8 文本，或冲突标记已被改动。请使用右上角「整文件处理」选择一种处理方式。') }}</p>
      </div>
      <template v-for="(b, i) in blocks" :key="`${b.index}:${st.sel[i].mode}:${editing?.index === i}`">
        <div :data-blk="i" @mousedown="st.current = i">
          <!-- 已选：标题条 + 最多 3 行结果 -->
          <div v-if="st.sel[i].mode !== 'pending' && editing?.index !== i" class="ck done">
            <div class="ck-h">
              <CircleCheck class="ic okc" />
              <b>{{ t('第 {n} 处已选：{n2}', { n: i + 1, n2: modeTitle(st.sel[i].mode, resOf(i).length, startOf(i, "mine")) }) }}</b>
              <span class="res">
                <Btn size="xs" :disabled="saving || !!editing" @click="cf.reselect(st, i)">{{ t('重新选择') }}</Btn>
                <Btn size="xs" :disabled="saving || !!editing" @click="startEdit(i)"><Pencil class="ic" />{{ st.sel[i].mode === "manual" ? t("继续编辑") : t("微调") }}</Btn>
              </span>
            </div>
            <div class="ck-res">
              <CfLines :lines="resOf(i).slice(0, RES_MAX)" :start="startOf(i, 'mine')" :file="file" :empty="t('（这一处没有内容，保存后会删除这些行）')" />
              <div v-if="resOf(i).length > RES_MAX" class="more-r">{{ t('还有 {RES_MAX} 行', { RES_MAX: resOf(i).length - RES_MAX }) }}</div>
            </div>
          </div>

          <!-- 原位手动编辑 -->
          <div v-else-if="editing?.index === i" class="ck editing">
            <div class="ck-h">
              <b>{{ t('第 {n} 处冲突，手动编辑中', { n: i + 1 }) }}</b><span class="loc">{{ blockLoc(i) }}</span>
              <span class="res">
                <Btn variant="out" size="xs" @click="cf.fillEdit(st, 'mine')">{{ t('填入我的') }}</Btn>
                <Btn variant="out" size="xs" @click="cf.fillEdit(st, 'theirs')">{{ t('填入服务器') }}</Btn>
                <Btn size="xs" @click="cf.cancelEdit(st)">{{ t('取消') }}</Btn>
                <Btn variant="primary" size="xs" :title="t('完成编辑（Cmd/Ctrl + Enter）')" @click="cf.finishEdit(st)"><Check class="ic" />{{ t('完成编辑') }}</Btn>
              </span>
            </div>
            <div class="ck-ref">
              <div>
                <div class="lab">{{ t('参考：我的修改（.mine）') }}</div>
                <CfLines :lines="b.mine" :start="startOf(i, 'mine')" :file="file" :empty="t('（没有内容）')" />
              </div>
              <div>
                <div class="lab">{{ t('参考：服务器版本（.r{right}）', { right: right ?? "" }) }}</div>
                <CfLines :lines="b.theirs" :start="startOf(i, 'theirs')" :file="file" :empty="t('（没有内容）')" />
              </div>
            </div>
            <div class="ck-hint"><span>{{ t('编辑最终合并代码（仅修改此冲突块，块外代码不受影响）') }}</span><span class="muted">{{ t('按 Esc 取消编辑') }}</span></div>
            <div class="ck-ed">
              <CfLines :lines="ctxBefore(i, 1)" :start="startOf(i, 'mine') - 1" :file="file" lock />
              <div class="ck-ed-in">
                <div class="ck-gut" aria-hidden="true"><span v-for="k in editLines" :key="k">{{ startOf(i, "mine") + k - 1 }}</span></div>
                <textarea
                  ref="editorEl"
                  :value="editing?.text ?? ''"
                  class="ck-ta"
                  :rows="editLines"
                  wrap="off"
                  spellcheck="false"
                  :aria-label="t('最终合并代码')"
                  @input="onEditorInput"
                  @keydown="onEditorKey"
                />
              </div>
            </div>
          </div>

          <!-- 待选择 -->
          <div v-else :class="['ck', { cur: st.current === i, collapsing: collapsing?.i === i }, collapsing?.i === i && `pick-${collapsing.mode}`]">
            <div class="ck-h">
              <b>{{ t('第 {n} 处冲突，待选择', { n: i + 1 }) }}</b><span class="loc">{{ blockLoc(i) }}</span>
              <span v-if="b.base && left != null" class="res">
                <Btn size="xs" :variant="st.sel[i].baseOpen ? 'ton' : 'default'" :disabled="saving" :title="t('展开或收起基础版本（B）')" @click="cf.toggleBase(st, i)">{{ st.sel[i].baseOpen ? t("收起基准 r{left}", { left }) : t("展开基准 r{left}", { left }) }}</Btn>
              </span>
            </div>
            <div v-if="b.before.length" class="ck-ctx"><CfLines :lines="ctxBefore(i, 1)" :start="startOf(i, 'mine') - 1" :file="file" dim /></div>
            <Transition name="ck-fold">
              <div v-if="st.sel[i].baseOpen && b.base" class="ck-fold">
                <div>
                  <div class="ck-side base full">
                    <div class="lab">{{ t('基础版本') }}<span class="who">{{ t('（.r{left}，更新前共同版本）', { left: left ?? "" }) }}</span></div>
                    <CfLines :lines="b.base" :start="startOf(i, 'base')" :file="file" :empty="t('（基础版本里没有这几行）')" />
                  </div>
                </div>
              </div>
            </Transition>
            <div class="ck-sides">
              <div class="ck-side mine">
                <div class="lab">{{ t('我的修改') }}<span class="who">.mine</span></div>
                <CfLines :lines="b.mine" :start="startOf(i, 'mine')" :file="file" :empty="t('（这一侧没有内容）')" />
              </div>
              <div class="ck-side theirs">
                <div class="lab">{{ t('服务器版本') }}<span class="who">{{ theirsWho ? `.${theirsWho}` : "" }}</span></div>
                <CfLines :lines="b.theirs" :start="startOf(i, 'theirs')" :file="file" :empty="t('（这一侧没有内容）')" />
              </div>
            </div>
            <div class="ck-acts">
              <Btn variant="ton" size="sm" :title="t('用我的（1）')" :disabled="saving || !!editing" @click="pick(i, 'mine')">{{ t('用我的') }}</Btn>
              <Btn variant="ton" size="sm" :title="t('用服务器的（2）')" :disabled="saving || !!editing" @click="pick(i, 'theirs')">{{ t('用服务器的') }}</Btn>
              <Btn variant="out" size="sm" :title="t('两边都留（3）')" :disabled="saving || !!editing" @click="pick(i, 'both')">{{ t('两边都留') }}</Btn>
              <Btn variant="out" size="sm" :title="t('手动编辑（E）')" :disabled="saving || !!editing" @click="startEdit(i)"><Pencil class="ic" />{{ t('手动编辑') }}</Btn>
            </div>
          </div>
        </div>
      </template>
    </div>

    <ConflictConfirm
      :open="whole !== null"
      :title="wholeText.title"
      :desc="wholeText.desc"
      :confirm-label="wholeText.label"
      :busy="saving"
      :name="name"
      :dir="dir"
      :loss-title="wholeText.lossTitle"
      :loss="wholeText.loss"
      :tip="wholeText.tip"
      :snap-note="WHOLE_NOTE"
      :snap-err="st?.snapFail"
      :skip-label="t('不存快照，仍要覆盖')"
      @confirm="confirmWhole(false)"
      @skip="confirmWhole(true)"
      @close="whole = null"
    />
    <ConfirmDialog
      :open="askExt !== undefined"
      :title="t('先把已选的写进文件吗？')"
      :desc="t('已选的 {chosen} 处还没写进文件，在外部工具里会从冲突原样开始。', { chosen })"
      :icon="SquareArrowOutUpRight"
      :confirm-label="t('仍然用外部工具')"
      @confirm="extConfirmed"
      @close="askExt = undefined"
    />
    <ConfirmDialog
      :open="overwrite !== null"
      :title="t('覆盖当前暂存的选择？')"
      :desc="t('当前文件有未保存的手动编辑或选择，继续将覆盖当前暂存选择。')"
      :icon="CircleAlert"
      :confirm-label="overwrite === 'mine' ? t('全部用我的') : t('全部用服务器的')"
      @confirm="confirmOverwrite"
      @close="overwrite = null"
    />
  </div>
</template>
