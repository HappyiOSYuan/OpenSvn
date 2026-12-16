<script setup lang="ts">
import { Check, ChevronDown, ChevronUp, CircleAlert, CircleCheck, Pencil, RefreshCw, RotateCcw, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import type { ResolveAccept } from "../../api/types";
import { useConflictStore } from "../../stores/conflict";
import { lineBases, plat, rangeText, resultLines, segEllipsis, type BlockMode } from "../../utils/conflict";
import Btn from "../ui/Btn.vue";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import ConflictConfirm from "./ConflictConfirm.vue";

const props = defineProps<{ path: string; file: string; name: string; dir: string }>();

const cf = useConflictStore();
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

const theirsHead = computed(() => {
  const r = right.value;
  if (r == null) return "服务器版本";
  const who = server.value?.author;
  return `服务器版本（.r${r}${who ? `，${who}` : ""}）`;
});
const baseHead = computed(() => `基础版本（.r${left.value}，更新前共同版本）`);
const theirsWho = computed(() => {
  const r = right.value;
  const who = server.value?.author;
  return r == null ? "" : who ? `r${r}，${who}` : `r${r}`;
});

function modeTitle(mode: BlockMode, lines: number, start: number): string {
  const range = rangeText(start, lines);
  switch (mode) {
    case "mine":
      return `用我的（${range}）`;
    case "theirs":
      return `用服务器的（${theirsWho.value ? `${theirsWho.value}，` : ""}${range}）`;
    case "both":
      return `两边都留（我的在前，${range}）`;
    default:
      return `手动编辑（${range}）`;
  }
}

// ---- keeping the current block in view ----
const bodyEl = ref<HTMLElement | null>(null);
function reveal(i: number) {
  void nextTick(() => {
    const el = bodyEl.value?.querySelector(`[data-blk="${i}"]`) as HTMLElement | null;
    el?.scrollIntoView({ block: "nearest" });
  });
}
watch(
  () => st.value.current,
  (i) => reveal(i),
);

function go(delta: number) {
  if (editing.value || n.value < 2) return;
  const next = Math.max(0, Math.min(n.value - 1, st.value.current + delta));
  st.value.current = next;
  reveal(next);
}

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
    root.value?.focus();
  } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    e.stopPropagation();
    cf.finishEdit(st.value);
    root.value?.focus();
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
  id: "mine-conflict" | "theirs-conflict" | "mine-full" | "theirs-full" | "base";
  title: string;
  tag: string;
  tone: "mine" | "theirs" | "err";
  desc: string;
  danger?: boolean;
  group?: string;
}
const menuItems = computed<MenuItem[]>(() => [
  { id: "mine-conflict", title: "冲突块全用我的", tag: "保留自动合并", tone: "mine", desc: "全部冲突处采用本地代码，冲突块之外的自动合并保留", group: "只动冲突块（保留冲突块外自动合并）" },
  { id: "theirs-conflict", title: "冲突块全用服务器的", tag: "保留自动合并", tone: "theirs", desc: `全部冲突处采用服务器${right.value != null ? ` r${right.value}` : ""}，冲突块之外的自动合并保留` },
  { id: "mine-full", title: "整个文件用我的", tag: "需确认", tone: "err", desc: "服务器本次对该文件的所有改动都丢弃，包括未冲突部分", danger: true, group: "整个文件替换（会丢弃改动，执行前需确认）" },
  { id: "theirs-full", title: "整个文件用服务器的", tag: "需确认", tone: "err", desc: "你在这个文件里的所有本地改动都丢弃，包括未冲突部分", danger: true },
  ...(left.value != null
    ? [{ id: "base", title: `回到基础版本 r${left.value}`, tag: "需确认", tone: "err", desc: `两边改动全部丢弃，回到更新前共同的版本 r${left.value}`, danger: true } as MenuItem]
    : []),
]);
const menuDisabled = computed(() => saving.value || !!editing.value);
function toggleMenu() {
  if (menuDisabled.value) return;
  menuOpen.value = !menuOpen.value;
  menuIdx.value = 0;
  if (menuOpen.value) void nextTick(() => menuEl.value?.focus());
}
function closeMenu(refocus = false) {
  menuOpen.value = false;
  if (refocus) root.value?.focus();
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
    closeMenu(true);
  }
}
function onDocDown(e: MouseEvent) {
  if (!menuOpen.value) return;
  const t = e.target as HTMLElement;
  if (t.closest(".dropdown-menu") || t.closest(".cf-menu-btn")) return;
  menuOpen.value = false;
}
document.addEventListener("mousedown", onDocDown, true);
onBeforeUnmount(() => document.removeEventListener("mousedown", onDocDown, true));

// ---- whole-file confirmations ----
const overwrite = ref<null | "mine" | "theirs">(null);
const whole = ref<null | "mine-full" | "theirs-full" | "base">(null);

function runMenu(item: MenuItem) {
  closeMenu(true);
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

const staged = computed(() => {
  const idx = st.value.sel.map((s, i) => (s.mode !== "pending" ? i + 1 : 0)).filter(Boolean);
  if (!idx.length) return "";
  return idx.length === 1 ? `你刚才暂存的第 ${idx[0]} 处选择结果` : `你刚才暂存的 ${idx.length} 处选择结果`;
});
const wholeText = computed(() => {
  const r = right.value != null ? `r${right.value}` : "服务器版本";
  const b = left.value != null ? `r${left.value}` : "基础版本";
  const where = n.value ? `该文件 ${n.value} 处冲突块里` : "该文件冲突块里";
  const extra = staged.value;
  switch (whole.value) {
    case "theirs-full":
      return {
        title: "用服务器版本覆盖整个文件？",
        desc: `「整个文件用服务器的」会直接以服务器 ${r} 覆盖本地文件并标记已解决：`,
        lossTitle: plat("以下本地改动将被覆盖（你的版本会先移到回收站，可从中找回）"),
        loss: [`${where}你的全部本地修改`, "冲突块外已被 svn 自动合并的本地改动（如有）", ...(extra ? [extra] : [])],
        tip: "如想保留冲突块之外的本地修改，请点「取消」，改用「冲突块全用服务器的」。",
        label: "确认覆盖整个文件",
      };
    case "mine-full":
      return {
        title: "用我的版本覆盖整个文件？",
        desc: "「整个文件用我的」会直接以你的本地文件覆盖工作副本并标记已解决：",
        lossTitle: `以下服务器改动将被本次丢弃（仍保留在服务器历史 ${r} 中，之后可再取回）`,
        loss: [`${where}服务器 ${r} 的全部修改`, "冲突块外原本已被 svn 自动合并的服务器本次改动", ...(extra ? [extra.replace("暂存的", "在冲突块里手动调整或暂存的")] : [])],
        tip: "如想保留冲突块之外服务器已自动合并的改动，请点「取消」，改用「冲突块全用我的」。",
        label: "确认用我的覆盖整个文件",
      };
    default:
      return {
        title: `放弃两边改动并回到基础版本 ${b}？`,
        desc: `「回到基础版本」会把整个文件恢复为更新前的共同版本 ${b} 并标记已解决：`,
        lossTitle: plat(`以下两边改动都将被放弃（你的版本会先移到回收站，服务器改动仍保留在 ${r} 历史中）`),
        loss: ["你在这个文件里的全部本地改动（包括冲突块内与冲突块外）", `服务器在 ${r} 对这个文件的全部改动`, ...(extra ? ["你刚才暂存的选择与手动编辑内容"] : [])],
        tip: "如果只想保留其中一方的改动，请点「取消」，逐块选择或使用其他处理方式。",
        label: "确认回到基础版本",
      };
  }
});
async function confirmWhole() {
  const accept = whole.value;
  if (!accept) return;
  const ok = await cf.resolveWhole(props.path, props.file, accept);
  void ok;
  whole.value = null;
}

// ---- save ----
function save() {
  void cf.saveBlocks(props.path, props.file);
}
function reopen() {
  void cf.load(props.path, props.file, true);
}

// ---- footer text ----
const foot = computed<{ icon: "alert" | "ok" | "edit" | "err" | "spin"; text: string }>(() => {
  if (saving.value) return { icon: "spin", text: "正在将合并结果写入工作副本并执行标记已解决，请稍候…" };
  if (editing.value) return { icon: "edit", text: `请先点击「完成编辑」或「取消」结束第 ${editing.value.index + 1} 处手动编辑` };
  if (failed.value) {
    return { icon: "err", text: st.value.stale ? "文件在外部被修改过，请重新打开后再选择" : "上次保存失败，排查锁定或文件占用后可重试保存" };
  }
  if (ready.value) return { icon: "ok", text: `${n.value} 处冲突已全部处理，保存后将写回文件、标记已解决并清理 .mine 等辅助文件` };
  if (n.value === 1) return { icon: "alert", text: "本文件仅 1 处冲突，选定后即可保存并标记已解决" };
  const left = st.value.sel.map((s, i) => (s.mode === "pending" ? i + 1 : 0)).filter(Boolean);
  const tail = left.length === 1 ? `第 ${left[0]} 处` : "全部冲突块";
  return { icon: "alert", text: `本文件已选 ${chosen.value} / ${n.value} 处，处理完${tail}后即可保存并标记已解决` };
});

// ---- keyboard ----
const root = ref<HTMLElement | null>(null);
function onKey(e: KeyboardEvent) {
  const t = e.target as HTMLElement;
  if (t.tagName === "TEXTAREA" || t.tagName === "INPUT") return;
  if (saving.value) return;
  const mod = e.metaKey || e.ctrlKey;
  if ((e.altKey && e.key === "ArrowUp") || (e.key === "F7" && e.shiftKey)) {
    e.preventDefault();
    go(-1);
    return;
  }
  if ((e.altKey && e.key === "ArrowDown") || (e.key === "F7" && !e.shiftKey)) {
    e.preventDefault();
    go(1);
    return;
  }
  if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (ready.value) save();
    return;
  }
  if (mod || e.altKey || editing.value || !n.value || menuOpen.value) return;
  const i = st.value.current;
  const sel = st.value.sel[i];
  if (!sel) return;
  const k = e.key.toLowerCase();
  if (sel.mode === "pending" && (k === "1" || k === "2" || k === "3")) {
    e.preventDefault();
    cf.choose(st.value, i, k === "1" ? "mine" : k === "2" ? "theirs" : "both");
  } else if (k === "e") {
    e.preventDefault();
    startEdit(i);
  } else if (k === "b" && sel.mode === "pending" && blocks.value[i].base) {
    e.preventDefault();
    cf.toggleBase(st.value, i);
  }
}

defineExpose({ focus: () => root.value?.focus() });

const dirShort = computed(() => segEllipsis(props.dir, 48));

/** Context lines shown around a block. */
const ctxBefore = (i: number, k: number) => blocks.value[i].before.slice(-k);
const ctxAfter = (i: number, k: number) => blocks.value[i].after.slice(0, k);
const startOf = (i: number, side: "mine" | "theirs" | "base") => bases.value[i][side];

</script>

<template>
  <div ref="root" class="cf-panel cf-text" tabindex="-1" @keydown="onKey">
    <div class="dhead">
      <StatusBadge kind="conflict" /><span class="dh-name trunc">{{ name }}</span><span class="dh-dir mono trunc" :title="file">{{ dirShort }}</span>
      <span class="grow" />
      <span v-if="ready && n > 1" class="tag ok"><CircleCheck class="ic xs tint-green" />{{ n }} / {{ n }} 处已选</span>
      <div v-else-if="n > 1" class="hunk-nav">
        <button type="button" :class="['hunk-nav-btn', { dis: st.current <= 0 || !!editing }]" aria-label="上一处冲突" title="上一处（Alt + ↑）" @click="go(-1)"><ChevronUp class="ic xs" /></button>
        <span class="hunk-nav-n">第 {{ st.current + 1 }} / {{ n }} 处</span>
        <button type="button" :class="['hunk-nav-btn', { dis: st.current >= n - 1 || !!editing }]" aria-label="下一处冲突" title="下一处（Alt + ↓）" @click="go(1)"><ChevronDown class="ic xs" /></button>
      </div>
      <span v-else-if="n === 1" class="tag neutral">共 1 处冲突</span>
      <button type="button" :class="['btn xs cf-menu-btn', { active: menuOpen, dis: menuDisabled }]" :disabled="menuDisabled" aria-haspopup="menu" :aria-expanded="menuOpen" @click="toggleMenu">
        整文件处理<component :is="menuOpen ? ChevronUp : ChevronDown" :class="['ic xs', { 'tint-blue': menuOpen }]" />
      </button>
    </div>

    <Transition name="cf-err">
      <div v-if="failed" class="inline-err" role="alert">
        <div class="inline-err-top">
          <div class="inline-err-l"><CircleAlert class="ic sm tint-red" /><span>{{ st.stale ? "文件在外部被修改过，你的选择无法写回" : `标记已解决失败，文件仍处于冲突状态，${n ? `下方 ${n} 处选择已完整保留` : "请重试"}` }}</span></div>
          <div class="hunk-acts">
            <button v-if="st.stale" type="button" class="btn danger-soft xs" @click="reopen"><RotateCcw class="ic xs tint-red" />重新打开</button>
            <button v-else-if="ready" type="button" class="btn danger-soft xs" @click="save"><RotateCcw class="ic xs tint-red" />重试</button>
            <button type="button" class="banner-close err-x" aria-label="关闭" @click="st.save = 'idle'"><X class="ic sm tint-red" /></button>
          </div>
        </div>
        <pre class="inline-err-raw selectable">{{ st.saveError }}</pre>
      </div>
    </Transition>

    <div ref="bodyEl" :class="['inline-body', { 'dim-lock': saving }]">
      <div v-if="hasProp" class="cf-note"><CircleAlert class="ic sm tint-amber" /><span>这个文件同时有属性冲突，保存并标记已解决时会一并标记，并保留你本地的属性值。</span></div>
      <div v-if="!detail.editable" class="cf-unsupported">
        <div class="state-ic warn"><CircleAlert class="ic md tint-amber" /></div>
        <div class="state-title">这个文件不能逐块处理</div>
        <p class="state-desc">文件不是 UTF-8 文本，或冲突标记已被改动。请使用右上角「整文件处理」选择一种处理方式。</p>
      </div>
      <template v-for="(b, i) in blocks" :key="`${b.index}:${st.sel[i].mode}:${editing?.index === i}`">
        <div :class="['cf-reveal', { cur: st.current === i, anim: st.fx }]" :data-blk="i" @mousedown="st.current = i">
          <div>
            <!-- 已选收拢 -->
            <div v-if="st.sel[i].mode !== 'pending' && editing?.index !== i" class="ic-resolved">
              <div class="ic-res-head">
                <span class="ic-res-title"><CircleCheck class="ic xs tint-green" />第 {{ i + 1 }} 处已选：{{ modeTitle(st.sel[i].mode, resultLines(b, st.sel[i].mode, st.sel[i].text).length, startOf(i, "mine")) }}</span>
                <span class="hunk-acts">
                  <button type="button" class="btn xs" :disabled="saving || !!editing" @click="cf.reselect(st, i)"><span class="t-full">重新选择</span><span class="t-short">重选</span></button>
                  <button type="button" class="btn xs" :disabled="saving || !!editing" @click="startEdit(i)"><Pencil class="ic xs" />{{ st.sel[i].mode === "manual" ? "继续编辑" : "微调" }}</button>
                </span>
              </div>
              <div class="code-pane">
                <div v-for="(l, k) in ctxBefore(i, 1)" :key="`b${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") - 1 }}</span><span class="code">{{ l }}</span></div>
                <div v-for="(l, k) in resultLines(b, st.sel[i].mode, st.sel[i].text)" :key="`r${k}`" class="dl ok"><span class="ln">{{ startOf(i, "mine") + k }}</span><span class="code">{{ l }}</span></div>
                <div v-if="resultLines(b, st.sel[i].mode, st.sel[i].text).length === 0" class="dl ok empty"><span class="ln" /><span class="code">（这一处没有内容，保存后会删除这些行）</span></div>
                <div v-for="(l, k) in ctxAfter(i, 1)" :key="`a${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") + resultLines(b, st.sel[i].mode, st.sel[i].text).length + k }}</span><span class="code">{{ l }}</span></div>
              </div>
            </div>

            <!-- 原位手动编辑 -->
            <div v-else-if="editing?.index === i" class="ic-block editing">
              <div class="ic-block-head">
                <span class="ic-res-title"><Pencil class="ic xs tint-blue" />第 {{ i + 1 }} 处冲突，手动编辑中（{{ rangeText(startOf(i, "mine"), b.mine.length) }}）</span>
                <span class="hunk-acts">
                  <button type="button" class="btn xs mine-soft" @click="cf.fillEdit(st, 'mine')">填入我的</button>
                  <button type="button" class="btn xs theirs-soft" @click="cf.fillEdit(st, 'theirs')">填入服务器</button>
                  <button type="button" class="btn xs" @click="cf.cancelEdit(st)">取消</button>
                  <button type="button" class="btn primary xs" title="完成编辑（Cmd/Ctrl + Enter）" @click="cf.finishEdit(st)"><Check class="ic xs inv" />完成编辑</button>
                </span>
              </div>
              <div class="ic-ref-grid">
                <div class="ic-ref-col">
                  <div class="ic-ref-bar mine"><span>参考：我的修改（.mine）</span></div>
                  <div class="code-pane">
                    <div v-for="(l, k) in b.mine" :key="k" class="dl mine"><span class="ln">{{ startOf(i, "mine") + k }}</span><span class="code">{{ l }}</span></div>
                    <div v-if="!b.mine.length" class="dl mine empty"><span class="ln" /><span class="code">（没有内容）</span></div>
                  </div>
                </div>
                <div class="ic-ref-col">
                  <div class="ic-ref-bar theirs"><span>参考：服务器版本（.r{{ right }}）</span></div>
                  <div class="code-pane">
                    <div v-for="(l, k) in b.theirs" :key="k" class="dl theirs"><span class="ln">{{ startOf(i, "theirs") + k }}</span><span class="code">{{ l }}</span></div>
                    <div v-if="!b.theirs.length" class="dl theirs empty"><span class="ln" /><span class="code">（没有内容）</span></div>
                  </div>
                </div>
              </div>
              <div class="ic-editor-bar">
                <span>编辑最终合并代码（仅修改此冲突块，块外代码不受影响）</span>
                <span class="muted ic-editor-tip">按 Esc 取消编辑</span>
              </div>
              <div class="code-pane ctx-soft">
                <div v-for="(l, k) in ctxBefore(i, 1)" :key="`b${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") - 1 }}</span><span class="code">{{ l }}</span></div>
              </div>
              <div class="ic-editor code-pane">
                <div class="ic-gutter" aria-hidden="true"><span v-for="k in editLines" :key="k" class="ln">{{ startOf(i, "mine") + k - 1 }}</span></div>
                <textarea
                  ref="editorEl"
                  :value="editing?.text ?? ''"
                  class="ic-textarea selectable"
                  :rows="editLines"
                  wrap="off"
                  spellcheck="false"
                  aria-label="最终合并代码"
                  @input="onEditorInput"
                  @keydown="onEditorKey"
                />
              </div>
              <div class="code-pane ctx-soft ctx-after">
                <div v-for="(l, k) in ctxAfter(i, 1)" :key="`a${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") + editLines + k }}</span><span class="code">{{ l }}</span></div>
              </div>
            </div>

            <!-- 待选展开 -->
            <div v-else class="ic-block">
              <div class="ic-block-head">
                <span>第 {{ i + 1 }} 处冲突，待选择（{{ rangeText(startOf(i, "mine"), b.mine.length) }}）</span>
                <span class="hunk-acts">
                  <button type="button" class="btn xs mine-soft" title="用我的（1）" :disabled="saving || !!editing" @click="cf.choose(st, i, 'mine')">用我的</button>
                  <button type="button" class="btn xs theirs-soft" title="用服务器的（2）" :disabled="saving || !!editing" @click="cf.choose(st, i, 'theirs')">用服务器的</button>
                  <button type="button" class="btn xs" title="两边都留（3）" :disabled="saving || !!editing" @click="cf.choose(st, i, 'both')">两边都留</button>
                  <button type="button" class="btn xs" title="手动编辑（E）" :disabled="saving || !!editing" @click="startEdit(i)"><Pencil class="ic xs" />手动编辑</button>
                  <button v-if="b.base" type="button" :class="['btn xs', { active: st.sel[i].baseOpen }]" title="展开或收起基础版本（B）" :disabled="saving" @click="cf.toggleBase(st, i)">
                    <span class="t-full">{{ st.sel[i].baseOpen ? "收起" : "展开" }}基准 r{{ left }}</span><span class="t-short">{{ st.sel[i].baseOpen ? "收基准" : "看基准" }}</span>
                  </button>
                </span>
              </div>
              <div v-if="b.before.length" class="code-pane">
                <div v-for="(l, k) in ctxBefore(i, 1)" :key="`b${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") - 1 }}</span><span class="code">{{ l }}</span></div>
              </div>
              <Transition name="cf-fold">
                <div v-if="st.sel[i].baseOpen && b.base" class="cf-fold">
                  <div>
                    <div class="ic-sub-head base first"><span>{{ baseHead }}</span><span class="muted ic-sub-n">{{ b.base.length }} 行</span></div>
                    <div class="code-pane">
                      <div v-for="(l, k) in b.base" :key="k" class="dl base"><span class="ln">{{ startOf(i, "base") + k }}</span><span class="code">{{ l }}</span></div>
                      <div v-if="!b.base.length" class="dl base empty"><span class="ln" /><span class="code">（没有内容）</span></div>
                    </div>
                  </div>
                </div>
              </Transition>
              <div :class="['ic-sub-head mine', { first: !b.before.length && !(st.sel[i].baseOpen && b.base) }]"><span>我的修改（.mine）</span><span class="muted ic-sub-n">{{ b.mine.length }} 行</span></div>
              <div class="code-pane">
                <div v-for="(l, k) in b.mine" :key="k" class="dl mine"><span class="ln">{{ startOf(i, "mine") + k }}</span><span class="code">{{ l }}</span></div>
                <div v-if="!b.mine.length" class="dl mine empty"><span class="ln" /><span class="code">（这一侧没有内容）</span></div>
              </div>
              <div class="ic-sub-head theirs"><span>{{ theirsHead }}</span><span class="muted ic-sub-n">{{ b.theirs.length }} 行</span></div>
              <div class="code-pane">
                <div v-for="(l, k) in b.theirs" :key="k" class="dl theirs"><span class="ln">{{ startOf(i, "theirs") + k }}</span><span class="code">{{ l }}</span></div>
                <div v-if="!b.theirs.length" class="dl theirs empty"><span class="ln" /><span class="code">（这一侧没有内容）</span></div>
              </div>
              <div v-if="b.after.length" class="code-pane ctx-top">
                <div v-for="(l, k) in ctxAfter(i, 2)" :key="`a${k}`" class="dl"><span class="ln">{{ startOf(i, "mine") + b.mine.length + k }}</span><span class="code">{{ l }}</span></div>
              </div>
            </div>
          </div>
        </div>
      </template>
    </div>

    <ProgressBar v-if="saving" />
    <div class="r-foot">
      <div class="r-foot-l">
        <RefreshCw v-if="foot.icon === 'spin'" class="ic sm tint-blue spin" />
        <CircleCheck v-else-if="foot.icon === 'ok'" class="ic sm tint-green" />
        <Pencil v-else-if="foot.icon === 'edit'" class="ic sm tint-blue" />
        <CircleAlert v-else :class="['ic sm', foot.icon === 'err' ? 'tint-red' : 'tint-amber']" />
        <span class="trunc">{{ foot.text }}</span>
      </div>
      <div class="r-foot-r">
        <Btn size="md" class="sm" :disabled="saving || !!editing || chosen === 0" dim @click="cf.resetAll(st)">重置选择</Btn>
        <Btn v-if="st.stale" variant="primary" class="sm" @click="reopen"><RotateCcw class="ic xs inv" />重新打开</Btn>
        <Btn v-else variant="primary" class="sm" :loading="saving" :disabled="!ready || !detail.editable" dim title="保存并标记已解决（Cmd/Ctrl + S）" @click="save">
          <template v-if="saving">正在保存…</template>
          <template v-else-if="failed"><RotateCcw class="ic xs inv" />重试保存并标记已解决</template>
          <template v-else><Check class="ic xs inv" />保存并标记已解决</template>
        </Btn>
      </div>
    </div>

    <Transition name="pop">
      <div v-if="menuOpen" ref="menuEl" class="dropdown-menu" role="menu" tabindex="-1" @keydown="onMenuKey">
        <template v-for="(m, i) in menuItems" :key="m.id">
          <div v-if="i === 2" class="dd-sep" />
          <div v-if="m.group" class="dd-group">{{ m.group }}</div>
          <button
            type="button"
            role="menuitem"
            :class="['dd-item', { hl: menuIdx === i && !m.danger, 'danger-item': m.danger, 'danger-hl': menuIdx === i && m.danger }]"
            @mouseenter="menuIdx = i"
            @click="runMenu(m)"
          >
            <span class="dd-title"><span>{{ m.title }}</span><span :class="['tag', m.tone]">{{ m.tag }}</span></span>
            <span class="dd-desc">{{ m.desc }}</span>
          </button>
        </template>
      </div>
    </Transition>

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
      @confirm="confirmWhole"
      @close="whole = null"
    />
    <ConfirmDialog
      :open="overwrite !== null"
      title="覆盖当前暂存的选择？"
      desc="当前文件有未保存的手动编辑或选择，继续将覆盖当前暂存选择。"
      :icon="CircleAlert"
      :confirm-label="overwrite === 'mine' ? '全部用我的' : '全部用服务器的'"
      @confirm="confirmOverwrite"
      @close="overwrite = null"
    />
  </div>
</template>
