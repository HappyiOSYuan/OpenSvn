<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, clauses } from "../../i18n";
import {
  ArrowLeftRight,
  ChevronDown,
  CircleAlert,
  Copy,
  EyeOff,
  FileDiff,
  FilePenLine,
  FileSearch,
  Files,
  Folder,
  FolderInput,
  History,
  Info,
  Link2,
  Lock,
  LockKeyhole,
  Pencil,
  Plus,
  Trash2,
  TriangleAlert,
  Undo2,
  X,
} from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import type { CommandError, DirItem, ItemDetail, SvnStatus } from "../../api/types";
import { toCommandError } from "../../api/svn";
import { useFilesStore, type InspTab } from "../../stores/files";
import { useWcStore } from "../../stores/wc";
import { fileManagerName, trashName } from "../../utils/conflict";
import { exactBytes, fmtSize, fmtWhen, isConflict, isUnversioned, kindOf, nameOf, parentOf, STATUS } from "../../utils/files";
import DiffPanel from "../diff/DiffPanel.vue";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import InspSide from "./InspSide.vue";
import type { FileActions } from "./useFileActions";

const props = defineProps<{
  wc: string;
  items: DirItem[];
  /** The status list of the working copy: what changed inside a directory. */
  changes: SvnStatus[];
  actions: FileActions;
  narrow: boolean;
  open: boolean;
  height: number;
  dragging: boolean;
  tip: boolean;
}>();
const emit = defineEmits<{ close: []; grip: [e: PointerEvent]; locate: [path: string] }>();

const files = useFilesStore();
const wcs = useWcStore();
const prefs = computed(() => files.prefs(props.wc));
const fs = computed(() => files.of(props.wc));

const item = computed(() => (props.items.length === 1 ? props.items[0] : null));
const multi = computed(() => props.items.length > 1);

// ---- what the item allows ----
function diffReason(i: DirItem): string {
  if (i.status === "unversioned" || i.status === "ignored") return t("还没有加入版本控制，没有基准可比");
  if (i.status === "missing") return t("磁盘上没有这个文件");
  if (i.status === "conflicted" || i.prop_status === "conflicted") return t("冲突要在冲突页处理");
  if (i.status === "deleted") return t("已记为删除，没有内容可比");
  if (i.status === "external") return t("外部定义的目录不计入这个工作副本的改动");
  if (i.kind === "dir") return i.prop_status === "modified" ? "" : t("目录里的改动在下面的列表里，点一项就能看");
  if (i.status === "normal" && i.prop_status !== "modified") return t("没有本地改动");
  return "";
}
const canProps = (i: DirItem) => !isUnversioned(i) && i.status !== "missing" && i.status !== "deleted" && i.status !== "external";
const tab = computed<InspTab>(() => {
  const t = prefs.value.tabPref;
  const i = item.value;
  if (!i) return "detail";
  if (t === "diff" && diffReason(i)) return "detail";
  if (t === "props" && !canProps(i)) return "detail";
  return t;
});
function setTab(t: InspTab) {
  files.setPref(props.wc, "tabPref", t);
}
const segOptions = computed(() => {
  const i = item.value;
  return [
    { value: "detail" as InspTab, label: t("详情") },
    { value: "diff" as InspTab, label: t("改动"), disabled: !!i && !!diffReason(i), title: i ? diffReason(i) : undefined },
    { value: "props" as InspTab, label: t("属性"), disabled: !!i && !canProps(i), title: i && !canProps(i) ? t("未加入版本控制的文件没有属性") : undefined },
  ];
});

// ---- detail (svn info, props, last commit) ----
const detail = ref<ItemDetail | null>(null);
const detailErr = ref("");
let token = 0;
async function loadDetail() {
  const i = item.value;
  const seq = ++token;
  detailErr.value = "";
  if (!i || isUnversioned(i) || i.status === "missing" && !i.revision) {
    detail.value = null;
    return;
  }
  try {
    const d = await files.readDetail(props.wc, i.path);
    if (seq === token) detail.value = d;
  } catch (e) {
    if (seq === token) {
      detail.value = null;
      detailErr.value = toCommandError(e).message;
    }
  }
}
watch(() => [item.value?.path, item.value?.status, item.value?.revision, fs.value.stamp, props.wc], loadDetail, { immediate: true });

// ---- locks ----
const lockable = (i: DirItem) => i.kind === "file" && !isUnversioned(i) && !["added", "deleted", "missing", "external"].includes(i.status) && !i.external;
const lockEntry = computed(() => (item.value ? fs.value.locks[item.value.path] ?? null : null));
watch(
  () => [item.value?.path, item.value?.locked, item.value?.needs_lock],
  () => {
    const i = item.value;
    if (i && lockable(i) && files.needsAutoLock(i)) void files.queryLock(props.wc, i.path);
  },
  { immediate: true },
);

// ---- tags, copy ----
const kindLabel = computed(() => (item.value ? kindOf(item.value)[0] : ""));
const url = computed(() => detail.value?.url ?? null);
const wrevNote = computed(() => (item.value?.status === "external" || item.value?.external ? t("外部仓库的版本") : ""));
const innerCount = computed(() => {
  const i = item.value;
  if (!i || i.kind !== "dir") return "";
  const ds = fs.value.dirs[i.path];
  if (!ds || ds.phase !== "ready") return t("还没读取，展开后显示");
  const vis = ds.items.filter((x) => x.status !== "ignored");
  const dirs = vis.filter((x) => x.kind === "dir").length;
  return clauses([t("{n} 个文件", { n: vis.length - dirs }), t("{n} 个目录", { n: dirs })]);
});
const pair = computed(() => (item.value ? files.pairOf(props.wc, item.value.path) : null));
const pairOther = computed(() => {
  const c = pair.value;
  const i = item.value;
  if (!c || !i) return null;
  const otherPath = c.missing === i.path ? c.untracked : c.missing;
  return { path: otherPath, name: nameOf(otherPath), missingName: nameOf(c.missing), untrackedName: nameOf(c.untracked), size: files.findItem(props.wc, c.untracked)?.size ?? null };
});

const tags = computed(() => {
  const i = item.value;
  if (!i) return [];
  const out: { text: string; cls: string; icon?: unknown }[] = [];
  const s = STATUS[i.status];
  if (i.copied && i.status === "added") out.push({ text: t("新增（带历史）"), cls: "add" });
  else if (s && i.status !== "external") out.push({ text: s.long, cls: i.status === "conflicted" || i.status === "deleted" ? "conf" : i.status === "modified" || i.status === "replaced" ? "mod" : i.status === "added" ? "add" : "neu" });
  if (pair.value) out.push({ text: t("可能是在{app}里改的名", { app: fileManagerName() }), cls: "mod", icon: FilePenLine });
  if (i.prop_status === "modified") out.push({ text: t("属性已修改"), cls: "mod" });
  if (i.status === "external") out.push({ text: t("外部定义"), cls: "neu", icon: Link2 });
  if (i.switched) out.push({ text: t("已切换"), cls: "neu", icon: ArrowLeftRight });
  const l = lockEntry.value?.info;
  if (l && (l.state === "stolen" || l.state === "broken")) out.push({ text: l.state === "stolen" ? t("锁被抢走") : t("锁已被打破"), cls: "conf", icon: LockKeyhole });
  else if (l?.state === "other") out.push({ text: t("{who} 锁定", { who: l.server?.owner ?? t("别人") }), cls: "mod", icon: Lock });
  else if (i.locked) out.push({ text: t("你加的锁"), cls: "pri", icon: Lock });
  if (i.needs_lock && i.kind === "file" && (i.readonly || l?.state === "other")) out.push({ text: t("只读"), cls: "neu" });
  if (!out.length) out.push({ text: t("没有本地改动"), cls: "neu" });
  return out;
});

const initial = (who: string | null | undefined) => {
  if (!who) return "?";
  // i18n-ignore: Chinese characters in a person's name
  return /[一-鿿]/.test(who) ? who.slice(-2) : who.slice(0, 2).toUpperCase();
};
const lastRev = computed(() => detail.value?.last_changed_revision ?? item.value?.commit_revision ?? null);
const stat = computed(() => (item.value ? wcs.snap(props.wc)?.stats[item.value.path] ?? null : null));
const baseRev = computed(() => wcs.snap(props.wc)?.revision);

// ---- directory: what changed inside ----
const innerChanges = computed(() => {
  const i = item.value;
  if (!i || i.kind !== "dir") return [];
  const prefix = `${i.path}/`;
  return props.changes.filter((s) => s.path.startsWith(prefix) && !["ignored", "external"].includes(s.status) && (s.status !== "normal" || s.prop_status === "modified" || s.prop_status === "conflicted"));
});
function letterOf(s: SvnStatus) {
  const st = STATUS[s.status];
  return s.status === "normal" ? { l: "P", c: "P" } : { l: st?.letter ?? "M", c: st?.cls ?? "M" };
}

// ---- state cards ----
const missingBaseRev = computed(() => item.value?.revision ?? item.value?.commit_revision ?? null);

// ---- props editing ----
const editing = ref<{ name: string; value: string } | null>(null);
const adding = ref<{ name: string; value: string; custom: boolean; menu: boolean } | null>(null);
const propErr = ref<CommandError | null>(null);
const busy = ref(false);
watch(() => item.value?.path, () => {
  editing.value = null;
  adding.value = null;
  propErr.value = null;
});
const propList = computed(() => detail.value?.props ?? []);
const changedProps = computed(() => (item.value?.prop_status === "modified" ? new Set(["*"]) : new Set<string>()));
const SUGGEST: { name: string; desc: string; dirOnly?: boolean }[] = [
  { name: "svn:externals", get desc() { return t("引入其他仓库的目录（只用于目录）"); }, dirOnly: true },
  { name: "svn:ignore", get desc() { return t("忽略这个目录里的未跟踪文件（只用于目录）"); }, dirOnly: true },
  { name: "svn:global-ignores", get desc() { return t("忽略这个目录及以下所有层的匹配文件（只用于目录）"); }, dirOnly: true },
  { name: "svn:keywords", get desc() { return t("展开 $Id$、$Revision$ 等关键字"); } },
  { name: "svn:eol-style", get desc() { return t("换行符：native、LF、CRLF"); } },
  { name: "svn:mime-type", get desc() { return t("文件类型，决定能否显示差异和合并"); } },
  { name: "svn:executable", get desc() { return t("可执行（macOS / Linux 检出时加执行权限）"); } },
  { name: "svn:needs-lock", get desc() { return t("必须先加锁才能修改，平时只读"); } },
];
const suggestions = computed(() => {
  const i = item.value;
  const have = new Set(propList.value.map((p) => p.name));
  return SUGGEST.filter((s) => !have.has(s.name) && (!s.dirOnly || i?.kind === "dir"));
});
const FIXED_STAR = new Set(["svn:executable", "svn:needs-lock"]);
function startEdit(name: string, value: string) {
  adding.value = null;
  propErr.value = null;
  editing.value = { name, value };
}
function startAdd() {
  editing.value = null;
  propErr.value = null;
  adding.value = { name: "", value: "", custom: false, menu: true };
}
function pickSuggest(name: string) {
  if (!adding.value) return;
  adding.value.menu = false;
  if (name === "") {
    adding.value.custom = true;
    adding.value.name = "";
    void nextTick(() => document.getElementById("fpropname")?.focus());
    return;
  }
  adding.value.custom = false;
  adding.value.name = name;
  adding.value.value = name === "svn:keywords" ? "Id Revision Author Date" : name === "svn:eol-style" ? "native" : FIXED_STAR.has(name) ? "*" : "";
}
const customBad = computed(() => {
  const a = adding.value;
  if (!a?.custom) return "";
  if (a.name.trim() === "") return "";
  if (a.name.startsWith("svn:")) return t("自定义属性名不能以 svn: 开头");
  if (/\s/.test(a.name)) return t("属性名不能包含空格");
  return "";
});
const canAdd = computed(() => !!adding.value && adding.value.name.trim() !== "" && !customBad.value && (FIXED_STAR.has(adding.value.name) || adding.value.value !== "" || adding.value.name === "svn:needs-lock"));
async function saveProp(name: string, value: string, isNew: boolean) {
  const i = item.value;
  if (!i || busy.value) return;
  busy.value = true;
  propErr.value = null;
  const err = await files.setProp(props.wc, i.path, name, FIXED_STAR.has(name) ? "*" : isNew ? value : value);
  busy.value = false;
  if (err) propErr.value = err;
  else {
    editing.value = null;
    adding.value = null;
    await loadDetail();
  }
}
async function removeProp(name: string, old: string) {
  const i = item.value;
  if (!i) return;
  if (await files.deleteProp(props.wc, i.path, name, old)) await loadDetail();
}
function rowsOf(v: string) {
  return Math.max(2, Math.min(10, v.split("\n").length));
}
const hintOf = (name: string) =>
  name === "svn:externals" ? t("每行一条：本地目录名 + 空格 + URL（可加 -r 固定版本）。") : name === "svn:keywords" ? t("空格分隔：Id、Revision、Author、Date、URL、Header。") : t("多行值按行保存。");

// ---- multi ----
const multiInfo = computed(() => {
  const list = props.items;
  const fl = list.filter((i) => i.kind !== "dir");
  const size = fl.reduce((a, i) => a + (i.status === "missing" ? 0 : i.size ?? 0), 0);
  const cnt = new Map<string, number>();
  for (const i of list) {
    // Counted by status code; `prop` and `clean` split the unchanged ones.
    const k = i.status === "normal" ? (i.prop_status === "modified" ? "prop" : "clean") : i.status;
    cnt.set(k, (cnt.get(k) ?? 0) + 1);
  }
  return { files: fl.length, dirs: list.length - fl.length, size, cnt: [...cnt.entries()] };
});
const revertable = computed(() => props.items.filter((i) => ["modified", "added", "deleted", "replaced", "conflicted", "missing"].includes(i.status) || i.prop_status === "modified"));
const untracked = computed(() => props.items.filter((i) => i.status === "unversioned"));
const lockables = computed(() => props.items.filter(lockable));
const tagCls = (k: string) => (k === "conflicted" ? "conf" : k === "modified" || k === "prop" || k === "replaced" ? "mod" : k === "added" ? "add" : "neu");
const tagText = (k: string) => (k === "prop" ? t("属性改动") : k === "clean" ? t("没有本地改动") : STATUS[k]?.long ?? k);

const showInsp = computed(() => props.open && props.items.length > 0);
const copyUrl = () => url.value && props.actions.copyText(url.value, () => t("已复制 URL"));
</script>

<template>
  <div :class="['finsp', { open: showInsp, dragging }]" :style="{ '--ih': `${height}px` }" role="region" :aria-label="t('检查条')">
    <div class="grip" :title="t('拖动调整高度')" @pointerdown="emit('grip', $event)" />
    <div v-if="tip && showInsp" class="ih-tip">{{ height }} px</div>
    <template v-if="showInsp">
      <!-- 多选 -->
      <div v-if="multi" :key="'multi'" :class="['finsp-in multi sw-in']">
        <div class="icol">
          <div class="insp-hd">
            <span class="ti dir"><Files /></span><span class="tn">{{ t("已选 {n} 项", { n: items.length }) }}</span>
            <Btn variant="ghost" size="sm" icon :title="t('取消选择（Esc）')" @click="files.select(wc, [])"><X /></Btn>
          </div>
          <div class="insp-tags"><span v-for="[k, n] in multiInfo.cnt" :key="k" :class="['tag', tagCls(k)]">{{ tagText(k) }} {{ n }}</span></div>
          <dl class="kvl">
            <dt>{{ t("文件") }}</dt><dd>{{ multiInfo.dirs ? t("{n} 个，另有 {dirs} 个目录", { n: multiInfo.files, dirs: multiInfo.dirs }) : t("{n} 个", { n: multiInfo.files }) }}</dd>
            <dt>{{ t("合计大小") }}</dt><dd>{{ fmtSize(multiInfo.size) }}<span v-if="multiInfo.dirs" class="dim">{{ t("（不含目录）") }}</span></dd>
          </dl>
          <div class="acts" style="margin-top: 12px">
            <Btn v-if="revertable.length" variant="out" size="xs" @click="actions.revert(revertable.map((i) => i.path))"><Undo2 class="ic sm" />{{ t("还原 {n} 项…", { n: revertable.length }) }}</Btn>
            <Btn v-if="untracked.length" variant="out" size="xs" @click="actions.add(untracked.map((i) => i.path))"><Plus class="ic sm" />{{ t("加入 {n} 项…", { n: untracked.length }) }}</Btn>
            <Btn v-if="lockables.length" variant="out" size="xs" @click="actions.lock(lockables.map((i) => i.path))"><Lock class="ic sm" />{{ t("加锁 {n} 项…", { n: lockables.length }) }}</Btn>
            <Btn variant="out" size="xs" @click="actions.move(items.map((i) => i.path))"><FolderInput class="ic sm" />{{ t("移动到…") }}</Btn>
            <Btn variant="out" size="xs" @click="actions.del(items.map((i) => i.path))"><Trash2 class="ic sm" />{{ t("删除…") }}</Btn>
          </div>
        </div>
        <div class="icol">
          <div class="sec">
            <div class="sec-h">{{ t("所选的项") }}</div>
            <div class="chg-list">
              <div v-for="i in items" :key="i.path" class="cl" @click="emit('locate', i.path)">
                <span v-if="STATUS[i.status] && i.status !== 'external'" :class="['badge', STATUS[i.status].cls]">{{ STATUS[i.status].letter }}</span>
                <component :is="i.kind === 'dir' ? Folder : kindOf(i)[1]" v-else />
                <span class="trunc" style="flex: none; max-width: 46%">{{ i.name }}</span>
                <span class="dir">{{ "\u200E" + (parentOf(i.path) || t('（根目录）')) + "\u200E" }}</span>
                <span class="sz">{{ i.kind === "dir" || i.status === "missing" ? "—" : fmtSize(i.size) }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 单个 -->
      <div v-else-if="item" :key="`${item.path}:${tab}`" :class="['finsp-in sw-in', { diff: tab !== 'detail' }]" :style="narrow && tab === 'detail' ? { gridTemplateColumns: '1fr 1fr' } : undefined">
        <div class="icol">
          <div class="insp-hd">
            <span :class="['ti', { dir: item.kind === 'dir' }]"><Folder v-if="item.kind === 'dir'" /><component :is="kindOf(item)[1]" v-else /></span>
            <span class="tn" :title="item.name">{{ item.name }}</span>
            <Seg v-if="!narrow" :options="segOptions" :model-value="tab" @update:model-value="setTab" />
            <Btn variant="ghost" size="sm" icon :title="t('隐藏检查条（空格）')" @click="emit('close')"><X /></Btn>
          </div>
          <div v-if="narrow" style="margin: -2px 0 8px"><Seg :options="segOptions" :model-value="tab" @update:model-value="setTab" /></div>
          <div class="insp-tags">
            <span v-for="t in tags" :key="t.text" :class="['tag', t.cls]"><component :is="t.icon" v-if="t.icon" class="ic" />{{ t.text }}</span>
          </div>
          <dl class="kvl">
            <dt>{{ t("路径") }}</dt>
            <dd class="mono"><span class="copyable"><span>{{ item.path }}</span><button class="cp" type="button" :title="t('复制路径')" @click="actions.copyPath([item.path])"><Copy /></button></span></dd>
            <template v-if="url">
              <dt>URL</dt>
              <dd class="mono"><span class="copyable"><span>{{ url }}</span><button class="cp" type="button" :title="t('复制 URL')" @click="copyUrl"><Copy /></button></span></dd>
            </template>
            <template v-if="item.kind === 'dir'"><dt>{{ t("包含") }}</dt><dd>{{ innerCount }}</dd></template>
            <template v-else><dt>{{ t("大小") }}</dt><dd>{{ clauses([item.status === "missing" ? "—" : fmtSize(item.size), kindLabel]) }}</dd></template>
            <template v-if="item.mtime && item.kind !== 'dir'"><dt>{{ t("本地修改") }}</dt><dd>{{ fmtWhen(item.mtime) }}</dd></template>
            <template v-if="item.revision != null"><dt>{{ t("工作副本") }}</dt><dd class="mono">r{{ item.revision }}<span v-if="wrevNote" class="dim">　{{ wrevNote }}</span></dd></template>
          </dl>
          <template v-if="narrow && tab === 'detail'"><div style="height: 14px" /><InspSide :wc="wc" :item="item" :detail="detail" :actions="actions" @tab="setTab" /></template>
        </div>

        <!-- 详情：中列 / 右列 -->
        <template v-if="tab === 'detail'">
          <div class="icol">
            <!-- 访达改名 -->
            <div v-if="pair && pairOther" class="ph-mini pair">
              <FilePenLine class="pi" />
              <div>
                <div class="pt">{{ t("看起来是在{app}里改的名", { app: fileManagerName() }) }}</div>
                <div class="pd"><T v-if="pairOther.size != null" k="{old} 不见了，同一目录多了 {new}，两者大小相同（{size}）、内容一致。按改名修复会用 svn move 记录这次改名，保留 {name} 的全部历史。" :params="{ size: pairOther.size != null ? exactBytes(pairOther.size) : '', name: pairOther.missingName }"><template #old><span class="mono">{{ pairOther.missingName }}</span></template><template #new><span class="mono">{{ pairOther.untrackedName }}</span></template></T><T v-else k="{old} 不见了，同一目录多了 {new}，两者大小相同、内容一致。按改名修复会用 svn move 记录这次改名，保留 {name} 的全部历史。" :params="{ size: pairOther.size != null ? exactBytes(pairOther.size) : '', name: pairOther.missingName }"><template #old><span class="mono">{{ pairOther.missingName }}</span></template><template #new><span class="mono">{{ pairOther.untrackedName }}</span></template></T></div>
                <div class="acts"><Btn variant="ton" size="xs" @click="actions.fixPair(pair)"><FilePenLine class="ic sm" />{{ t("按改名修复") }}</Btn><Btn variant="out" size="xs" @click="actions.notPair(pair)">{{ t("不是改名") }}</Btn></div>
              </div>
            </div>
            <!-- 冲突 -->
            <div v-else-if="isConflict(item)" class="ph-mini conf">
              <TriangleAlert class="pi" />
              <div>
                <div class="pt">{{ item.kind === "dir" ? t('目录的属性有冲突') : t('这个文件有冲突') }}</div>
                <div class="pd">{{ item.kind === "dir" ? t('目录属性和服务器的改动冲突，解决后才能提交。') : t('更新时你的改动和服务器的改动碰在一起，解决后才能提交。') }}</div>
                <div class="acts"><Btn variant="red" size="xs" @click="actions.resolve(item.path)">{{ t("去解决") }}</Btn></div>
              </div>
            </div>
            <!-- 未跟踪 -->
            <div v-else-if="item.status === 'unversioned'" class="ph-mini">
              <FileSearch class="pi" />
              <div>
                <div class="pt">{{ t("还没有加入版本控制") }}</div>
                <div class="pd">{{ t("加入后会出现在提交里。不想要可以忽略（写进上级目录的 svn:ignore），或者移到{trash}。", { trash: trashName() }) }}</div>
                <div class="acts">
                  <Btn variant="ton" size="xs" @click="actions.add([item.path])"><Plus class="ic sm" />{{ t("加入版本控制") }}</Btn>
                  <Btn variant="out" size="xs" @click="actions.ignore([item.path], item.kind === 'dir' ? 'dir' : 'file')"><EyeOff class="ic sm" />{{ t("忽略…") }}</Btn>
                  <Btn variant="out" size="xs" @click="actions.del([item.path])"><Trash2 class="ic sm" />{{ t("移到{trash}…", { trash: trashName() }) }}</Btn>
                </div>
              </div>
            </div>
            <!-- 缺失 -->
            <div v-else-if="item.status === 'missing'" class="ph-mini">
              <CircleAlert class="pi" />
              <div>
                <div class="pt">{{ t("磁盘上没有这个文件") }}</div>
                <div class="pd">{{ missingBaseRev != null ? t("svn 还在管理它。还原会把 r{rev} 的内容取回来；确实不要了，用「删除」记为删除，提交后生效。如果是在{app}里改了名，可以手动配对成改名。", { rev: missingBaseRev, app: fileManagerName() }) : t("svn 还在管理它。还原会把内容取回来；确实不要了，用「删除」记为删除，提交后生效。如果是在{app}里改了名，可以手动配对成改名。", { app: fileManagerName() }) }}</div>
                <div class="acts">
                  <Btn variant="out" size="xs" @click="actions.revert([item.path])"><Undo2 class="ic sm" />{{ missingBaseRev != null ? t("还原（取回 r{rev}）", { rev: missingBaseRev }) : t("还原") }}</Btn>
                  <Btn variant="out" size="xs" @click="actions.del([item.path])"><Trash2 class="ic sm" />{{ t("记为删除…") }}</Btn>
                  <Btn variant="out" size="xs" @click="actions.manualPair(item.path)"><FilePenLine class="ic sm" />{{ t("配对为改名…") }}</Btn>
                </div>
              </div>
            </div>
            <!-- 已删除 -->
            <div v-else-if="item.status === 'deleted'" class="ph-mini">
              <Trash2 class="pi" />
              <div>
                <div class="pt">{{ t("已记为删除") }}</div>
                <div class="pd">{{ item.moved_to ? t('它已经移到 {path}。', { path: item.moved_to }) : t('提交后它会从仓库里删除，历史保留。') }}{{ t("提交前可以还原。") }}</div>
                <div class="acts"><Btn variant="out" size="xs" @click="actions.revert([item.path])"><Undo2 class="ic sm" />{{ t("还原") }}</Btn></div>
              </div>
            </div>
            <!-- 目录：里面的改动 -->
            <div v-else-if="item.kind === 'dir'" class="sec">
              <template v-if="innerChanges.length">
                <div class="sec-h">{{ t("里面的改动") }}<span class="muted">{{ innerChanges.length }}</span><span class="sp" />
                  <button v-if="innerChanges.length > 5" class="link-btn" @click="files.setPref(wc, 'onlyChanged', true)">{{ t("只看有改动") }}</button>
                </div>
                <div class="chg-list">
                  <div v-for="s in innerChanges.slice(0, 5)" :key="s.path" class="cl" @click="emit('locate', s.path)">
                    <span :class="['badge', letterOf(s).c]">{{ letterOf(s).l }}</span>
                    <span class="trunc" style="flex: none; max-width: 55%">{{ nameOf(s.path) }}</span>
                    <span class="dir">{{ "\u200E" + parentOf(s.path).slice(item.path.length + 1) + "\u200E" }}</span>
                  </div>
                </div>
                <div v-if="innerChanges.length > 5" class="none-t" style="margin-top: 4px">{{ t("还有 {n} 项", { n: innerChanges.length - 5 }) }}</div>
              </template>
              <template v-else>
                <div class="sec-h">{{ t("里面的改动") }}</div>
                <div class="none-t">{{ item.status === "external" ? t('外部定义的目录不计入这个工作副本的改动。') : t('没有本地改动。') }}</div>
              </template>
            </div>
            <!-- 最后一次提交 -->
            <div v-if="item.status !== 'unversioned' && item.status !== 'missing' && item.status !== 'deleted' && !pair && !isConflict(item)" :class="{ sec: true }" :style="item.kind === 'dir' ? 'margin-top: 14px' : ''">
              <div class="sec-h">{{ t("最后一次提交") }}</div>
              <div v-if="lastRev != null && (detail || item.commit_author)" class="commit">
                <span class="av">{{ initial(detail?.last_changed_author ?? item.commit_author) }}</span>
                <div style="min-width: 0; flex: 1">
                  <div class="who"><button class="rv" type="button" :title="t('在历史里打开这次提交')" @click="actions.history(item.path)">r{{ lastRev }}</button><span>{{ detail?.last_changed_author ?? item.commit_author }}</span><span class="when">{{ fmtWhen(detail?.last_changed_date ?? item.commit_date) }}</span></div>
                  <div v-if="detail?.last_message" class="cmsg">{{ detail.last_message }}</div>
                  <div class="acts" style="margin-top: 8px">
                    <Btn variant="out" size="xs" @click="actions.history(item.path)"><History class="ic sm" />{{ t("查看历史") }}</Btn>
                    <Btn v-if="item.kind !== 'dir'" variant="out" size="xs" @click="actions.history(item.path, true)"><FileSearch class="ic sm" />{{ t("逐行追溯") }}</Btn>
                  </div>
                  <div v-if="item.copied && item.moved_from" class="none-t" style="margin-top: 6px">{{ t("这是 {name} 的历史；提交后从新名称继续。", { name: nameOf(item.moved_from) }) }}</div>
                </div>
              </div>
              <div v-else-if="detailErr" class="none-t">{{ detailErr }}</div>
              <div v-else class="none-t">{{ item.status === "added" ? t('新增的文件，提交后才有版本记录。') : detail ? t('没有提交记录。') : t('正在读取…') }}</div>
            </div>
            <div v-else-if="item.status === 'unversioned' || item.status === 'ignored'" class="sec" style="margin-top: 14px">
              <div class="sec-h">{{ t("最后一次提交") }}</div>
              <div class="none-t">{{ item.status === "ignored" ? t('被 svn:ignore 忽略，不在版本控制里。') : t('还没有加入版本控制，没有提交记录。') }}</div>
            </div>
          </div>
          <div v-if="!narrow" class="icol">
            <InspSide :wc="wc" :item="item" :detail="detail" :actions="actions" @tab="setTab" />
          </div>
        </template>

        <!-- 改动 -->
        <div v-else-if="tab === 'diff'" class="icol flush">
          <div class="idh">
            <span v-if="STATUS[item.status] && item.status !== 'normal'" :class="['badge', STATUS[item.status].cls]">{{ STATUS[item.status].letter }}</span>
            <span v-else :class="['badge', 'P']">P</span>
            <span v-if="stat" class="num"><span class="a">+{{ stat.added }}</span> <span class="d">−{{ stat.removed }}</span></span>
            <span v-else-if="item.prop_status === 'modified' && item.status === 'normal'" class="lbl">{{ t("属性改动") }}</span>
            <span class="lbl">{{ baseRev != null ? t("相对基准 r{rev}，行内", { rev: baseRev }) : t("相对基准，行内") }}</span>
            <span class="sp" />
            <Btn variant="out" size="xs" @click="actions.inChanges(item.path)"><FileDiff class="ic sm" />{{ t("在改动视图中打开") }}</Btn>
            <Btn variant="out" size="xs" @click="actions.revert([item.path])"><Undo2 class="ic sm" />{{ t("还原…") }}</Btn>
          </div>
          <DiffPanel :path="wc" :file="item.path" mode="inline" :stamp="fs.stamp" compact />
        </div>

        <!-- 属性 -->
        <div v-else class="icol flush">
          <div class="pe">
            <div class="pe-head"><span>{{ t("svn 属性") }}</span><span class="muted">{{ item.kind === "dir" ? t('目录') : t('文件') }}　{{ item.path }}</span><span class="sp" /><Btn variant="out" size="xs" :disabled="!!adding" @click="startAdd"><Plus class="ic sm" />{{ t("添加属性") }}</Btn></div>
            <div class="pe-body">
              <div v-for="p in propList" :key="p.name">
                <div v-if="editing?.name === p.name" class="pe-row edit">
                  <div class="pe-k"><span class="kname">{{ p.name }}</span></div>
                  <div class="pe-v">
                    <textarea v-model="editing.value" :class="['tx', { bad: propErr }]" :rows="rowsOf(editing.value)" spellcheck="false" :aria-label="t('{name} 的值', { name: p.name })" @keydown.meta.enter="saveProp(p.name, editing.value, false)" @keydown.ctrl.enter="saveProp(p.name, editing.value, false)" />
                    <div v-if="propErr" class="fe"><CircleAlert /><span><b>{{ t("svn 没有接受这个值") }}</b><span class="mono">{{ propErr.message }}</span></span></div>
                    <div v-else class="fh">{{ hintOf(p.name) }}</div>
                    <div class="acts" style="margin-top: 8px"><Btn variant="out" size="xs" @click="editing = null; propErr = null">{{ t("取消") }}</Btn><Btn variant="primary" size="xs" :loading="busy" @click="saveProp(p.name, editing.value, false)">{{ t("保存") }}</Btn></div>
                  </div>
                </div>
                <div v-else :class="['pe-row', { chg: changedProps.has('*') && false }]">
                  <div class="pe-k"><span class="kname" :title="p.name">{{ p.name }}</span></div>
                  <div class="pe-v">{{ p.value }}</div>
                  <div class="pe-a">
                    <Btn variant="ghost" size="xs" icon :title="t('编辑')" @click="startEdit(p.name, p.value)"><Pencil /></Btn>
                    <Btn variant="ghost" size="xs" icon :title="t('删除这个属性')" @click="removeProp(p.name, p.value)"><Trash2 /></Btn>
                  </div>
                </div>
              </div>
              <div v-if="adding" class="pe-row edit">
                <div class="pe-k">
                  <template v-if="adding.custom">
                    <div class="fi-inp-s focus"><input id="fpropname" v-model="adding.name" spellcheck="false" :placeholder="t('例如 settle:owner')" /><ChevronDown @click.stop="adding.menu = !adding.menu" /></div>
                    <div v-if="customBad" class="fh" style="color: var(--text-danger)">{{ customBad }}</div>
                  </template>
                  <button v-else type="button" :class="['fi-inp-s', { focus: adding.menu }]" @click="adding.menu = !adding.menu"><span class="mono">{{ adding.name }}</span><span v-if="!adding.name" class="ph">{{ t("属性名") }}</span><ChevronDown /></button>
                  <div v-if="adding.menu" class="pe-menu">
                    <button v-for="s in suggestions" :key="s.name" type="button" class="mi" @click="pickSuggest(s.name)"><span class="m2"><span class="mono">{{ s.name }}</span><small>{{ s.desc }}</small></span></button>
                    <div class="msep" />
                    <button type="button" class="mi" @click="pickSuggest('')"><span class="m2"><span>{{ t("自定义属性名…") }}</span><small>{{ t("例如 settle:owner，不能以 svn: 开头") }}</small></span></button>
                  </div>
                </div>
                <div class="pe-v">
                  <template v-if="adding.name === 'svn:eol-style'">
                    <Seg :options="[{ value: 'native', label: 'native' }, { value: 'LF', label: 'LF' }, { value: 'CRLF', label: 'CRLF' }]" :model-value="adding.value || 'native'" @update:model-value="adding!.value = $event" />
                  </template>
                  <div v-else-if="FIXED_STAR.has(adding.name)" class="fh" style="margin-top: 0">{{ t("这个属性只看有没有，OpenSvn 会把值设为 *。") }}</div>
                  <template v-else>
                    <textarea v-model="adding.value" :class="['tx', { bad: propErr }]" :rows="rowsOf(adding.value)" spellcheck="false" :placeholder="t('值')" :aria-label="t('属性值')" />
                    <div v-if="adding.name" class="fh">{{ hintOf(adding.name) }}</div>
                  </template>
                  <div v-if="propErr" class="fe"><CircleAlert /><span><b>{{ t("svn 没有接受这个值") }}</b><span class="mono">{{ propErr.message }}</span></span></div>
                  <div class="acts" style="margin-top: 8px"><Btn variant="out" size="xs" @click="adding = null; propErr = null">{{ t("取消") }}</Btn><Btn variant="primary" size="xs" :disabled="!canAdd" :loading="busy" @click="saveProp(adding.name, adding.value, true)">{{ t("添加") }}</Btn></div>
                </div>
              </div>
              <div v-if="!propList.length && !adding" class="none-t" style="padding: 12px 14px">{{ t("还没有属性。") }}</div>
            </div>
            <div class="pe-foot"><Info /><span>{{ t("保存即执行 svn propset / propdel，是本地属性改动，提交后才对别人生效；改过的属性会出现在「改动」分段和提交里。") }}</span></div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>
