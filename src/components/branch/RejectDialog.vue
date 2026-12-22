<script setup lang="ts">
import { t, listText } from "../../i18n";
import LogLink from "../ui/LogLink.vue";
import { Copy, Lock, ShieldX } from "lucide-vue-next";
import { computed } from "vue";
import { useMergeStore } from "../../stores/merge";
import { useWorkspaceStore } from "../../stores/workspace";
import { useNarrow } from "../../composables/useNarrow";
import Btn from "../ui/Btn.vue";
import PrecommitModal from "../commit/PrecommitModal.vue";
import "../../styles/branch.css";

/** 提交被服务器拒绝（branches handoff 2.9，540 宽）：目录权限（authz）或 pre-commit 钩子，输出原样显示。 */
const mg = useMergeStore();
const ws = useWorkspaceStore();
const narrow = useNarrow();

const path = computed(() => ws.currentPath ?? "");
const rj = computed(() => mg.rejectionOf(path.value));
const rec = computed(() => mg.recordOf(path.value));
const authz = computed(() => rj.value?.kind === "authz");
const revert = computed(() => rec.value?.kind === "revert");
const title = computed(() => (authz.value ? t("服务器拒绝了这次提交") : t("服务器的提交检查拒绝了这次提交")));
const sub = computed(() => {
  const r = rj.value;
  if (!r) return "";
  if (!authz.value) return t("服务器上的 pre-commit 钩子不允许这次提交。下面是钩子的输出，原样显示。");
  const who = r.user ? t("你的账号 {user}", { user: r.user }) : t("你的账号");
  const p = { who, target: r.target };
  return rec.value?.mergeinfo && !revert.value
    ? t("{who} 没有 {target} 的写权限。合并要改根目录上的合并信息（svn:mergeinfo），这台服务器只允许管理员这样做。", p)
    : t("{who} 没有 {target} 的写权限。", p);
});
const hookParts = computed(() => {
  const r = rj.value;
  if (!r || authz.value) return { prefix: [] as string[], body: "" };
  const lines = r.message.split("\n");
  const first = r.hook.split("\n")[0]?.trim();
  const at = first ? lines.findIndex((l) => l.includes(first)) : -1;
  return { prefix: at > 0 ? lines.slice(Math.max(0, at - 2), at) : [], body: r.hook || r.message };
});
const note = computed(() => mg.adminNote(path.value));
</script>

<template>
  <PrecommitModal :open="mg.rejDlg.open && !!rj" :title="title" :sub="sub" tone="err" :width="540" :narrow="narrow" :body-max="narrow ? 380 : 560" closable @close="mg.rejDlg.open = false">
    <template #icon><Lock v-if="authz" class="ic" /><ShieldX v-else class="ic" /></template>
    <div v-if="rj" class="rej-dlg" style="display: contents">
      <div class="pk-body-in" style="display: flex; flex-direction: column; gap: 10px; padding: 2px 8px 4px">
        <dl class="rej-kv" style="margin: 0">
          <div><dt>{{ t('拒绝方式') }}</dt><dd>{{ authz ? t("目录权限（authz）") : t("提交检查（pre-commit 钩子）") }}</dd></div>
          <div><dt>{{ t('提交到') }}</dt><dd class="mono">{{ rj.target }}</dd></div>
          <div v-if="rec && revert"><dt>{{ t('提交内容') }}</dt><dd>{{ t('撤销 {revs}', { revs: listText(rec.revs.map((x) => `r${x}`)) }) }}</dd></div>
          <div v-else-if="rec"><dt>{{ t('合并内容') }}</dt><dd>{{ t('{sourceName} 的 {n} 个版本', { sourceName: rec.sourceName, n: rec.count }) }}</dd></div>
        </dl>
        <div class="rej-l rej-lk">{{ authz ? t("svn 原始报错") : t("钩子输出") }}<LogLink /></div>
        <pre class="rej-raw"><template v-if="authz">{{ rj.message }}</template><template v-else><span v-for="(l, i) in hookParts.prefix" :key="i" class="dim">{{ l }}{{ "\n" }}</span>{{ hookParts.body }}</template></pre>
        <div class="note ok" style="margin: 0"><span><b>{{ revert ? t("撤销结果还在工作副本里，没有丢。") : rec ? t("合并结果还在工作副本里，没有丢。") : t("你的改动还在工作副本里，没有丢。") }}</b>{{ revert ? (authz ? t("可以把下面这段发给管理员，请他来处理；也可以退回到撤销之前。") : t("等冻结结束再提交，或者按钩子的说明处理；也可以退回到撤销之前。")) : rec ? t("可以把下面这段发给管理员，请他来合并；也可以撤销这次合并。") : t("可以把下面这段发给管理员，请他看一下。") }}</span></div>
        <template v-if="!(revert && !authz)">
          <div class="rej-l">{{ t('给管理员的说明') }}</div>
          <pre class="rej-raw adm">{{ note }}</pre>
        </template>
        <div v-if="rec && !revert" class="adm-tip">{{ t('管理员合并并提交之后，撤销你这边的合并再更新，就能拿到同样的结果。') }}</div>
      </div>
    </div>
    <template #footer>
      <Btn v-if="rec" variant="ghost" class="red-t" @click="mg.rejDlg.open = false; mg.askUndo(rec.snapshotId)">{{ revert ? t("退回操作前") : t("撤销这次合并") }}</Btn>
      <span v-else />
      <span class="pk-acts">
        <Btn variant="out" @click="mg.rejDlg.open = false">{{ t('关闭') }}</Btn>
        <Btn variant="primary" data-autofocus @click="revert && !authz ? mg.copyHook() : mg.copyAdminNote()"><Copy class="ic" />{{ revert && !authz ? t("复制钩子输出") : t("复制给管理员的说明") }}</Btn>
      </span>
    </template>
  </PrecommitModal>
</template>
