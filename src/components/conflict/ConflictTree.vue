<script setup lang="ts">
import { Check, FilePenLine, FileX, TriangleAlert } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import type { TreeChoice } from "../../api/types";
import { useConflictStore } from "../../stores/conflict";
import { useHistoryStore } from "../../stores/history";
import { fullDateTime } from "../../utils/format";
import { plat, segEllipsis, treeKind, TREE_TITLE } from "../../utils/conflict";
import DiffPanel from "../diff/DiffPanel.vue";
import Btn from "../ui/Btn.vue";
import CfFail from "./CfFail.vue";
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
const dirShort = computed(() => (props.dir ? `\u200E${segEllipsis(props.dir, 48)}\u200E` : ""));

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
const heading = computed(() => TREE_TITLE[kind.value]);
const who = computed(() => `${R.value}${server.value?.author ? ` ${server.value.author}` : ""}`);
const lead = computed(() => {
  switch (kind.value) {
    case "edit-delete":
      return `你本地改过这个文件，而 ${who.value} 在服务器上删除了它。svn 无法自动决定保留哪一边。`;
    case "delete-edit":
      return `你本地删除了这个文件，而 ${who.value} 在服务器上修改了它。svn 无法自动决定保留哪一边。`;
    case "add-add":
      return `你本地和 ${who.value} 都新增了同名文件。svn 无法自动决定保留哪一边。`;
    default:
      return "树冲突没有可按行合并的文本块。这种类型没有更多可选的处理方式，可以保留当前工作副本里的状态并标记已解决。";
  }
});
const raw = computed(() => tree.value?.description || (tree.value ? `reason: ${tree.value.reason}，action: ${tree.value.action}` : ""));

const actionTag = computed(() => {
  switch (tree.value?.action) {
    case "delete":
      return { text: "删除", tone: "conf" };
    case "add":
      return { text: "新增", tone: "add" };
    case "edit":
      return { text: "已修改", tone: "mod" };
    default:
      return { text: tree.value?.action ?? "", tone: "neu" };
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
async function run(skip = false) {
  await cf.saveTree(props.path, props.file, skip);
  if (!st.value?.snapFail) confirming.value = false;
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
  <div class="cf-fill cf-tree" tabindex="-1" @keydown="onKey">
    <div class="cf-dh">
      <span class="badge C" aria-label="冲突">C</span>
      <div class="cf-dt">
        <div class="fn trunc">{{ name }}</div>
        <div class="fp trunc" :title="file">{{ dirShort }}</div>
      </div>
      <span class="tag conf">树冲突</span>
    </div>

    <CfFail
      v-if="failed"
      title="标记已解决失败，树冲突仍在"
      :raw="st.saveError"
      :stale="st.stale"
      can-retry
      @retry="run"
      @reopen="reopen"
      @close="st.save = 'idle'"
    />

    <div :class="['cf-scroll', { locked: saving }]">
      <div class="tree-b">
        <div class="tb-t"><TriangleAlert class="ic" />{{ heading }}</div>
        <p>{{ lead }}</p>
        <template v-if="raw">
          <div class="raw-l">svn 原始说明</div>
          <div class="raw">{{ raw }}</div>
        </template>
      </div>

      <div v-if="kind !== 'other'" class="facts">
        <div class="fact">
          <div class="fh"><FilePenLine class="ic" />本地工作副本</div>
          <div v-if="kind === 'edit-delete'" class="fs">{{ stat ? `文件当前仍在磁盘，共 ${total} 行改动` : "文件当前仍在磁盘，含你未提交的修改" }}</div>
          <div v-else-if="kind === 'delete-edit'" class="fs">你在本地删除了这个{{ tree?.victim_kind === "dir" ? "目录" : "文件" }}。</div>
          <div v-else class="fs">本地也新增了同名的{{ tree?.victim_kind === "dir" ? "目录" : "文件" }}，内容在磁盘上。</div>
          <span v-if="stat && kind === 'edit-delete'" class="num"><span class="a">+{{ stat.added }}</span><span class="d">−{{ stat.removed }}</span></span>
          <button v-if="kind === 'edit-delete'" type="button" class="lnk" @click="showDiff = !showDiff">{{ showDiff ? "收起本地修改差异" : "查看本地修改差异" }}</button>
        </div>
        <div class="fact">
          <div class="fh"><FileX class="ic" />服务器 {{ R }}<span v-if="server?.author" class="muted">{{ server.author }}</span></div>
          <div><span :class="['tag', actionTag.tone]">{{ actionTag.text }}</span></div>
          <div v-if="server?.message" class="fs">{{ server.message.split("\n")[0] }}</div>
          <div v-else class="fs">没有取得这次提交的说明</div>
          <div v-if="server?.date" class="fs">{{ fullDateTime(server.date) }}</div>
          <button v-if="right != null" type="button" class="lnk" @click="openHistory">在历史中查看 {{ R }}</button>
        </div>
      </div>

      <div v-if="showDiff" class="cf-diff">
        <DiffPanel :path="path" :file="file" mode="inline" compact :stamp="stamp" />
      </div>

      <div class="cf-card">
        <h3>选择处理方式</h3>
        <div role="radiogroup" aria-label="处理方式">
          <div
            v-for="c in choices"
            :key="c.id"
            :class="['cf-opt', { on: st.treeChoice === c.id }]"
            role="radio"
            :aria-checked="st.treeChoice === c.id"
            :tabindex="st.treeChoice === c.id ? 0 : -1"
            @click="pick(c.id)"
            @keydown="onCardKey"
          >
            <span :class="['radio', { on: st.treeChoice === c.id }]" />
            <div style="flex: 1; min-width: 0">
              <div class="ot"><b>{{ c.title }}</b><span v-if="c.tag" :class="['tag', c.tone === 'err' ? 'conf' : 'neu']">{{ c.tag }}</span></div>
              <div class="os">{{ c.desc }}</div>
              <div v-if="c.warn" class="ow">{{ c.warn }}</div>
            </div>
          </div>
        </div>
        <div class="cf-foot">
          <span class="muted">{{ picked ? "" : "先选一种处理方式" }}</span>
          <Btn variant="primary" :loading="saving" :disabled="!picked" @click="submit">
            <template v-if="saving">正在保存…</template>
            <template v-else><Check class="ic" />确认并标记已解决</template>
          </Btn>
        </div>
      </div>
    </div>

    <ConflictConfirm
      :open="confirming"
      :icon="FileX"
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
      :snap-note="picked?.id === 'accept_delete' ? '移除前也会把本地文件存为快照，之后可以在工作区顶栏「时光机」里恢复。' : undefined"
      :snap-err="st?.snapFail"
      skip-label="不存快照，仍要移除"
      @confirm="run(false)"
      @skip="run(true)"
      @close="confirming = false"
    />
  </div>
</template>
