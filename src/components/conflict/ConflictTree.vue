<script setup lang="ts">
import { Check, CircleAlert, FileWarning, FileX, RefreshCw, RotateCcw, X } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import type { TreeChoice } from "../../api/types";
import { useConflictStore } from "../../stores/conflict";
import { useHistoryStore } from "../../stores/history";
import { fullDateTime } from "../../utils/format";
import { plat, segEllipsis, treeKind, TREE_TITLE } from "../../utils/conflict";
import DiffPanel from "../diff/DiffPanel.vue";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import ConflictConfirm from "./ConflictConfirm.vue";

const props = defineProps<{
  path: string;
  file: string;
  name: string;
  dir: string;
  stat: { added: number; removed: number } | null;
  stamp: number;
}>();
const cf = useConflictStore();
const router = useRouter();
const hs = useHistoryStore();

const st = computed(() => cf.get(props.path, props.file)!);
const detail = computed(() => st.value.detail!);
const tree = computed(() => detail.value.tree);
const kind = computed(() => treeKind(tree.value));
const right = computed(() => detail.value.right_revision);
const server = computed(() => cf.serverOf(props.path, props.file, right.value));
const saving = computed(() => st.value.save === "saving");
const failed = computed(() => st.value.save === "failed");
const R = computed(() => (right.value != null ? `r${right.value}` : "服务器版本"));
const dirShort = computed(() => segEllipsis(props.dir, 48));

interface Choice {
  id: TreeChoice;
  title: string;
  tag?: string;
  tone?: "mine" | "err";
  desc: string;
  warn?: string;
  confirm?: boolean;
  foot: string;
}
const statText = computed(() => (props.stat ? `+${props.stat.added} −${props.stat.removed}` : ""));
const total = computed(() => (props.stat ? props.stat.added + props.stat.removed : 0));

const choices = computed<Choice[]>(() => {
  switch (kind.value) {
    case "edit-delete": {
      const out: Choice[] = [
        {
          id: "keep",
          title: "保留我的文件",
          tag: "变为新增（带历史）",
          tone: "mine",
          desc: `标记已解决后，文件继续留在磁盘并完整保留${statText.value ? ` ${statText.value} 行` : "你的"}修改，状态变为「新增（带历史）」，下次提交时会把它重新加回服务器。`,
          foot: "保留我的文件（标记已解决后状态变为新增带历史）",
        },
      ];
      if (detail.value.can_accept_delete) {
        out.push({
          id: "accept_delete",
          title: "接受服务器的删除",
          tag: "需确认",
          tone: "err",
          confirm: true,
          desc: plat(`执行前会将本地文件复制一份移到回收站，再标记已解决并从工作副本删除，与服务器 ${R.value} 保持一致。`),
          warn: plat(props.stat ? `本地修改的 ${statText.value} 行（共 ${total.value} 行改动）会随副本移到回收站，可从中找回。` : "你的本地修改会随副本移到回收站，可从中找回。"),
          foot: "接受服务器的删除（本地文件会先移到回收站，点击后确认）",
        });
      }
      return out;
    }
    case "delete-edit":
      return [
        {
          id: "keep",
          title: "保持本地删除",
          tag: "需确认",
          tone: "err",
          confirm: true,
          desc: `标记已解决后文件保持已删除，服务器 ${R.value} 对它的修改不会进入你的工作副本，提交后会把删除带到服务器。`,
          foot: "保持本地删除（会丢弃服务器本次修改，点击后确认）",
        },
        {
          id: "restore",
          title: "恢复服务器修改后的文件",
          desc: `标记已解决并把文件还原为服务器 ${R.value} 的最新版本，你的本地删除会被取消。`,
          foot: "恢复服务器修改后的文件",
        },
      ];
    case "add-add":
      return [
        {
          id: "keep",
          title: "保留我的文件",
          desc: "标记已解决，保留磁盘上的本地文件内容，下次提交时它会替换服务器上同名的新增文件。",
          foot: "保留我的文件（保留磁盘上的本地内容）",
        },
        {
          id: "use_theirs",
          title: "改用服务器新增的文件",
          tag: "需确认",
          tone: "err",
          confirm: true,
          desc: plat(`执行前会将本地文件复制一份移到回收站，再还原为服务器 ${R.value} 新增的版本，本地文件内容不会留在工作副本里。`),
          foot: "改用服务器新增的文件（本地文件会先移到回收站，点击后确认）",
        },
      ];
    default:
      return [
        {
          id: "keep",
          title: "保留我的现状",
          desc: "保留当前工作副本里的状态并标记已解决（svn resolve --accept working）。",
          foot: "保留我的现状",
        },
      ];
  }
});
watch(
  choices,
  (list) => {
    if (!st.value.treeChoice || !list.some((c) => c.id === st.value.treeChoice)) st.value.treeChoice = list[0]?.id ?? null;
  },
  { immediate: true },
);
const picked = computed(() => choices.value.find((c) => c.id === st.value.treeChoice) ?? null);
const heading = computed(() => (kind.value === "other" ? TREE_TITLE.other : `树冲突：${TREE_TITLE[kind.value]}`));
const lead = computed(() => {
  switch (kind.value) {
    case "edit-delete":
      return "树冲突没有可按行合并的文本块，请核对两边改动后，在下方选择保留本地文件或接受服务器删除。";
    case "delete-edit":
      return "树冲突没有可按行合并的文本块，请核对两边改动后，在下方选择保持本地删除或恢复服务器修改后的文件。";
    case "add-add":
      return "树冲突没有可按行合并的文本块，请核对两边内容后，在下方选择保留你的文件或改用服务器新增的文件。";
    default:
      return "树冲突没有可按行合并的文本块。这种类型没有更多可选的处理方式，可以保留当前工作副本里的状态并标记已解决。";
  }
});
const raw = computed(() => tree.value?.description || (tree.value ? `reason: ${tree.value.reason}，action: ${tree.value.action}` : ""));

const actionTag = computed(() => {
  switch (tree.value?.action) {
    case "delete":
      return { text: "已删除", tone: "err" };
    case "add":
      return { text: "新增", tone: "ok" };
    case "edit":
      return { text: "已修改", tone: "neutral" };
    default:
      return { text: tree.value?.action ?? "", tone: "neutral" };
  }
});

const showDiff = ref(false);
const confirming = ref(false);

function pick(id: TreeChoice) {
  if (saving.value) return;
  st.value.treeChoice = id;
}
function onCardKey(e: KeyboardEvent) {
  if (saving.value) return;
  const list = choices.value;
  const i = list.findIndex((c) => c.id === st.value.treeChoice);
  if (e.key === "ArrowDown" || e.key === "ArrowRight" || e.key === "ArrowUp" || e.key === "ArrowLeft") {
    e.preventDefault();
    const d = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : -1;
    pick(list[(i + d + list.length) % list.length].id);
  } else if (e.key === "Enter") {
    e.preventDefault();
    submit();
  }
}
function onKey(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    submit();
  }
}
function submit() {
  if (!picked.value || saving.value) return;
  if (picked.value.confirm) confirming.value = true;
  else void run();
}
async function run() {
  await cf.saveTree(props.path, props.file);
  confirming.value = false;
}
function reopen() {
  void cf.load(props.path, props.file, true);
}
function openHistory() {
  if (right.value == null) return;
  hs.selected = right.value;
  void router.push({ name: "history" });
}

const confirmText = computed(() => {
  const c = picked.value?.id;
  const kindNow = kind.value;
  if (kindNow === "edit-delete" && c === "accept_delete") {
    return {
      title: "接受服务器删除并移除本地文件？",
      desc: plat("执行前会先将本地文件复制一份移到回收站，再标记树冲突已解决并从工作副本删除："),
      lossTitle: plat("以下内容将从工作副本移除（原文件会移到回收站，可从中找回）"),
      loss: [
        plat(`本地文件 ${props.name} 将从工作副本删除，并保留副本在回收站`),
        ...(props.stat ? [plat(`尚未提交的本地改动（新增 ${props.stat.added} 行、删除 ${props.stat.removed} 行，共 ${total.value} 行改动）会随副本移到回收站，可从回收站找回`)] : []),
      ],
      tip: "如果需要保留这些本地修改在工作副本中，请点「取消」，改选「保留我的文件」。",
      label: plat("确认移到回收站并标记已解决"),
      stat: props.stat,
    };
  }
  if (kindNow === "delete-edit") {
    return {
      title: "保持本地删除并丢弃服务器的修改？",
      desc: "「保持本地删除」会标记树冲突已解决，文件继续保持已删除：",
      lossTitle: `以下服务器改动不会进入你的工作副本（仍保留在服务器历史 ${R.value} 中）`,
      loss: [`服务器 ${R.value} 对 ${props.name} 的修改`],
      tip: "如果需要这些修改，请点「取消」，改选「恢复服务器修改后的文件」。",
      label: "确认保持本地删除",
      stat: null,
    };
  }
  return {
    title: "用服务器新增的文件覆盖本地同名文件？",
    desc: plat("执行前会先将本地文件复制一份移到回收站，再还原为服务器版本并标记已解决："),
    lossTitle: plat("以下内容将被覆盖（原文件会移到回收站，可从中找回）"),
    loss: [`本地文件 ${props.name} 的内容将被服务器新增的版本替换`],
    tip: "如果需要保留本地内容，请点「取消」，改选「保留我的文件」。",
    label: plat("确认移到回收站并标记已解决"),
    stat: null,
  };
});
</script>

<template>
  <div class="cf-panel cf-tree" tabindex="-1" @keydown="onKey">
    <div class="dhead">
      <StatusBadge kind="conflict" /><span class="dh-name trunc">{{ name }}</span><span class="dh-dir mono trunc" :title="file">{{ dirShort }}</span>
      <span class="grow" />
      <span class="tag warn">树冲突</span>
    </div>

    <div v-if="failed" class="inline-err" role="alert">
      <div class="inline-err-top">
        <div class="inline-err-l"><CircleAlert class="ic sm tint-red" /><span>标记已解决失败，树冲突仍在</span></div>
        <div class="hunk-acts">
          <button v-if="st.stale" type="button" class="btn danger-soft xs" @click="reopen"><RotateCcw class="ic xs tint-red" />重新打开</button>
          <button v-else type="button" class="btn danger-soft xs" @click="run"><RotateCcw class="ic xs tint-red" />重试</button>
          <button type="button" class="banner-close err-x" aria-label="关闭" @click="st.save = 'idle'"><X class="ic sm tint-red" /></button>
        </div>
      </div>
      <pre class="inline-err-raw selectable">{{ st.saveError }}</pre>
    </div>

    <div :class="['tree-inline', { 'dim-lock': saving }]">
      <div class="tree-banner">
        <div class="tree-banner-ic"><FileWarning class="ic tint-amber" /></div>
        <div class="grow">
          <div class="tree-banner-title">{{ heading }}</div>
          <div class="tree-banner-desc">{{ lead }}</div>
          <div v-if="raw" class="tree-raw selectable">svn 原始说明：{{ raw }}</div>
        </div>
      </div>

      <div v-if="kind !== 'other'" class="tree-compare">
        <div class="tree-card">
          <div class="tree-card-h mine"><span>本地工作副本</span><span v-if="stat && kind !== 'delete-edit'" class="stat"><span class="plus">+{{ stat.added }}</span><span class="minus">−{{ stat.removed }}</span></span></div>
          <div class="tree-card-body">
            <div v-if="kind === 'delete-edit'">你在本地删除了这个{{ tree?.victim_kind === "dir" ? "目录" : "文件" }}。</div>
            <div v-else-if="kind === 'add-add'">本地也新增了同名的{{ tree?.victim_kind === "dir" ? "目录" : "文件" }}，内容在磁盘上。</div>
            <div v-else class="row-between">
              <span class="muted tree-sub">{{ stat ? `文件当前仍在磁盘，共 ${total} 行改动` : "文件当前仍在磁盘，含你未提交的修改" }}</span>
              <button type="button" class="link link-btn" @click="showDiff = !showDiff">{{ showDiff ? "收起本地修改差异" : "查看本地修改差异" }}</button>
            </div>
          </div>
        </div>
        <div class="tree-card">
          <div class="tree-card-h theirs">
            <span class="trunc">服务器 {{ R }}{{ server?.author ? `（${server.author}）` : "" }}</span>
            <span :class="['tag', actionTag.tone]"><FileX v-if="tree?.action === 'delete'" class="ic xs tint-red" />{{ actionTag.text }}</span>
          </div>
          <div class="tree-card-body">
            <div v-if="server?.message" class="tree-msg">提交说明：{{ server.message.split("\n")[0] }}</div>
            <div v-else class="muted">没有取得这次提交的说明</div>
            <div class="row-between">
              <span class="muted tree-sub">{{ fullDateTime(server?.date) }}</span>
              <button v-if="right != null" type="button" class="link link-btn" @click="openHistory">在历史中查看 {{ R }}</button>
            </div>
          </div>
        </div>
      </div>

      <div v-if="showDiff" class="tree-diff">
        <DiffPanel :path="path" :file="file" mode="inline" compact :stamp="stamp" />
      </div>

      <div :class="['choice-list', { single: choices.length === 1 }]" role="radiogroup" aria-label="处理方式">
        <div
          v-for="c in choices"
          :key="c.id"
          :class="['choice-card', { on: st.treeChoice === c.id }]"
          role="radio"
          :aria-checked="st.treeChoice === c.id"
          :tabindex="st.treeChoice === c.id ? 0 : -1"
          @click="pick(c.id)"
          @keydown="onCardKey"
        >
          <span class="radio" />
          <div class="grow">
            <div class="choice-title"><span>{{ c.title }}</span><span v-if="c.tag" :class="['tag', c.tone]">{{ c.tag }}</span></div>
            <div class="choice-desc">{{ c.desc }}</div>
            <div v-if="c.warn" class="choice-warn">{{ c.warn }}</div>
          </div>
        </div>
      </div>
    </div>

    <ProgressBar v-if="saving" />
    <div class="r-foot">
      <div class="r-foot-l">
        <RefreshCw v-if="saving" class="ic sm tint-blue spin" />
        <FileWarning v-else class="ic sm tint-blue" />
        <span class="trunc">{{ saving ? "正在标记已解决，请稍候…" : picked ? `已选：${plat(picked.foot)}` : "请选择一种处理方式" }}</span>
      </div>
      <div class="r-foot-r">
        <Btn v-if="st.stale" variant="primary" class="sm" @click="reopen"><RotateCcw class="ic xs inv" />重新打开</Btn>
        <Btn v-else variant="primary" class="sm" :loading="saving" :disabled="!picked" dim @click="submit">
          <template v-if="saving">正在保存…</template>
          <template v-else><Check class="ic xs inv" />确认并标记已解决</template>
        </Btn>
      </div>
    </div>

    <ConflictConfirm
      :open="confirming"
      :title="confirmText.title"
      :desc="confirmText.desc"
      :confirm-label="confirmText.label"
      :busy="saving"
      :name="name"
      :dir="dir"
      :stat="confirmText.stat"
      :loss-title="confirmText.lossTitle"
      :loss="confirmText.loss"
      :tip="confirmText.tip"
      @confirm="run"
      @close="confirming = false"
    />
  </div>
</template>
