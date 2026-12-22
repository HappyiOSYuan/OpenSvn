<script setup lang="ts">
import { t, clauses } from "../../i18n";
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
const R = computed(() => (right.value != null ? `r${right.value}` : t("服务器版本")));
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
          title: t("保留我的文件"),
          tag: t("变为新增（带历史）"),
          tone: "mine",
          desc: statText.value
            ? t("标记已解决后，文件继续留在磁盘并完整保留 {n} 行修改，状态变为「新增（带历史）」，下次提交时会把它重新加回服务器。", { n: statText.value })
            : t("标记已解决后，文件继续留在磁盘并完整保留你的修改，状态变为「新增（带历史）」，下次提交时会把它重新加回服务器。"),
          foot: t("保留我的文件（标记已解决后状态变为新增带历史）"),
        },
      ];
      if (detail.value.can_accept_delete) {
        out.push({
          id: "accept_delete",
          title: t("接受服务器的删除"),
          tag: t("需确认"),
          tone: "err",
          confirm: true,
          desc: plat(t("执行前会将本地文件复制一份移到回收站，再标记已解决并从工作副本删除，与服务器 {n} 保持一致。", { n: R.value })),
          warn: plat(props.stat ? t("本地修改的 {n} 行（共 {n2} 行改动）会随副本移到回收站，可从中找回。", { n: statText.value, n2: total.value }) : t("你的本地修改会随副本移到回收站，可从中找回。")),
          foot: t("接受服务器的删除（本地文件会先移到回收站，点击后确认）"),
        });
      }
      return out;
    }
    case "delete-edit":
      return [
        {
          id: "keep",
          title: t("保持本地删除"),
          tag: t("需确认"),
          tone: "err",
          confirm: true,
          desc: t("标记已解决后文件保持已删除，服务器 {n} 对它的修改不会进入你的工作副本，提交后会把删除带到服务器。", { n: R.value }),
          foot: t("保持本地删除（会丢弃服务器本次修改，点击后确认）"),
        },
        {
          id: "restore",
          title: t("恢复服务器修改后的文件"),
          desc: t("标记已解决并把文件还原为服务器 {n} 的最新版本，你的本地删除会被取消。", { n: R.value }),
          foot: t("恢复服务器修改后的文件"),
        },
      ];
    case "add-add":
      return [
        {
          id: "keep",
          title: t("保留我的文件"),
          desc: t("标记已解决，保留磁盘上的本地文件内容，下次提交时它会替换服务器上同名的新增文件。"),
          foot: t("保留我的文件（保留磁盘上的本地内容）"),
        },
        {
          id: "use_theirs",
          title: t("改用服务器新增的文件"),
          tag: t("需确认"),
          tone: "err",
          confirm: true,
          desc: plat(t("执行前会将本地文件复制一份移到回收站，再还原为服务器 {n} 新增的版本，本地文件内容不会留在工作副本里。", { n: R.value })),
          foot: t("改用服务器新增的文件（本地文件会先移到回收站，点击后确认）"),
        },
      ];
    default:
      return [
        {
          id: "keep",
          title: t("保留我的现状"),
          desc: t("保留当前工作副本里的状态并标记已解决（svn resolve --accept working）。"),
          foot: t("保留我的现状"),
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
      return t("你本地改过这个文件，而 {n} 在服务器上删除了它。svn 无法自动决定保留哪一边。", { n: who.value });
    case "delete-edit":
      return t("你本地删除了这个文件，而 {n} 在服务器上修改了它。svn 无法自动决定保留哪一边。", { n: who.value });
    case "add-add":
      return t("你本地和 {n} 都新增了同名文件。svn 无法自动决定保留哪一边。", { n: who.value });
    default:
      return t("树冲突没有可按行合并的文本块。这种类型没有更多可选的处理方式，可以保留当前工作副本里的状态并标记已解决。");
  }
});
const raw = computed(() => tree.value?.description || (tree.value ? clauses([`reason: ${tree.value.reason}`, `action: ${tree.value.action}`]) : ""));

const actionTag = computed(() => {
  switch (tree.value?.action) {
    case "delete":
      return { text: t("删除", { ctx: "status" }), tone: "conf" };
    case "add":
      return { text: t("新增"), tone: "add" };
    case "edit":
      return { text: t("已修改"), tone: "mod" };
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
      title: t("接受服务器删除并移除本地文件？"),
      desc: plat(t("执行前会先将本地文件复制一份移到回收站，再标记树冲突已解决并从工作副本删除：")),
      lossTitle: plat(t("以下内容将从工作副本移除（原文件会移到回收站，可从中找回）")),
      loss: [
        plat(t("本地文件 {name} 将从工作副本删除，并保留副本在回收站", { name: props.name })),
        ...(props.stat ? [plat(t("尚未提交的本地改动（新增 {added} 行、删除 {removed} 行，共 {n} 行改动）会随副本移到回收站，可从回收站找回", { added: props.stat.added, removed: props.stat.removed, n: total.value }))] : []),
      ],
      tip: t("如果需要保留这些本地修改在工作副本中，请点「取消」，改选「保留我的文件」。"),
      label: plat(t("确认移到回收站并标记已解决")),
      stat: props.stat,
    };
  }
  if (kindNow === "delete-edit") {
    return {
      title: t("保持本地删除并丢弃服务器的修改？"),
      desc: t("「保持本地删除」会标记树冲突已解决，文件继续保持已删除："),
      lossTitle: t("以下服务器改动不会进入你的工作副本（仍保留在服务器历史 {n} 中）", { n: R.value }),
      loss: [t("服务器 {n} 对 {name} 的修改", { n: R.value, name: props.name })],
      tip: t("如果需要这些修改，请点「取消」，改选「恢复服务器修改后的文件」。"),
      label: t("确认保持本地删除"),
      stat: null,
    };
  }
  return {
    title: t("用服务器新增的文件覆盖本地同名文件？"),
    desc: plat(t("执行前会先将本地文件复制一份移到回收站，再还原为服务器版本并标记已解决：")),
    lossTitle: plat(t("以下内容将被覆盖（原文件会移到回收站，可从中找回）")),
    loss: [t("本地文件 {name} 的内容将被服务器新增的版本替换", { name: props.name })],
    tip: t("如果需要保留本地内容，请点「取消」，改选「保留我的文件」。"),
    label: plat(t("确认移到回收站并标记已解决")),
    stat: null,
  };
});
</script>

<template>
  <div class="cf-fill cf-tree" tabindex="-1" @keydown="onKey">
    <div class="cf-dh">
      <span class="badge C" :aria-label="t('冲突')">C</span>
      <div class="cf-dt">
        <div class="fn trunc">{{ name }}</div>
        <div class="fp trunc" :title="file">{{ dirShort }}</div>
      </div>
      <span class="tag conf">{{ t('树冲突') }}</span>
    </div>

    <CfFail
      v-if="failed"
      :title="t('标记已解决失败，树冲突仍在')"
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
          <div class="raw-l">{{ t('svn 原始说明') }}</div>
          <div class="raw">{{ raw }}</div>
        </template>
      </div>

      <div v-if="kind !== 'other'" class="facts">
        <div class="fact">
          <div class="fh"><FilePenLine class="ic" />{{ t('本地工作副本') }}</div>
          <div v-if="kind === 'edit-delete'" class="fs">{{ stat ? t("文件当前仍在磁盘，共 {total} 行改动", { total }) : t("文件当前仍在磁盘，含你未提交的修改") }}</div>
          <div v-else-if="kind === 'delete-edit'" class="fs">{{ tree?.victim_kind === "dir" ? t("你在本地删除了这个目录。") : t("你在本地删除了这个文件。") }}</div>
          <div v-else class="fs">{{ tree?.victim_kind === "dir" ? t("本地也新增了同名的目录，内容在磁盘上。") : t("本地也新增了同名的文件，内容在磁盘上。") }}</div>
          <span v-if="stat && kind === 'edit-delete'" class="num"><span class="a">+{{ stat.added }}</span><span class="d">−{{ stat.removed }}</span></span>
          <button v-if="kind === 'edit-delete'" type="button" class="lnk" @click="showDiff = !showDiff">{{ showDiff ? t("收起本地修改差异") : t("查看本地修改差异") }}</button>
        </div>
        <div class="fact">
          <div class="fh"><FileX class="ic" />{{ t('服务器 {n}', { ctx: 'heading', n: R }) }}<span v-if="server?.author" class="muted">{{ server.author }}</span></div>
          <div><span :class="['tag', actionTag.tone]">{{ actionTag.text }}</span></div>
          <div v-if="server?.message" class="fs">{{ server.message.split("\n")[0] }}</div>
          <div v-else class="fs">{{ t('没有取得这次提交的说明') }}</div>
          <div v-if="server?.date" class="fs">{{ fullDateTime(server.date) }}</div>
          <button v-if="right != null" type="button" class="lnk" @click="openHistory">{{ t('在历史中查看 {R}', { R }) }}</button>
        </div>
      </div>

      <div v-if="showDiff" class="cf-diff">
        <DiffPanel :path="path" :file="file" mode="inline" compact :stamp="stamp" />
      </div>

      <div class="cf-card">
        <h3>{{ t('选择处理方式') }}</h3>
        <div role="radiogroup" :aria-label="t('处理方式')">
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
          <span class="muted">{{ picked ? "" : t("先选一种处理方式") }}</span>
          <Btn variant="primary" :loading="saving" :disabled="!picked" @click="submit">
            <template v-if="saving">{{ t('正在保存…') }}</template>
            <template v-else><Check class="ic" />{{ t('确认并标记已解决') }}</template>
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
      :snap-note="picked?.id === 'accept_delete' ? t('移除前也会把本地文件存为快照，之后可以在工作区顶栏「时光机」里恢复。') : undefined"
      :snap-err="st?.snapFail"
      :skip-label="t('不存快照，仍要移除')"
      @confirm="run(false)"
      @skip="run(true)"
      @close="confirming = false"
    />
  </div>
</template>
