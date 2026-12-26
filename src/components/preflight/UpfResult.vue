<script setup lang="ts">
import { t, clauses, getLang } from "../../i18n";
import { Archive, CircleCheck, FolderOpen, GitMerge, TriangleAlert, Undo2 } from "lucide-vue-next";
import { computed } from "vue";
import { useRouter } from "vue-router";
import { appPath, openPath } from "../../api/bridge";
import { toCommandError } from "../../api/svn";
import { platformName } from "../../platform";
import { usePodStore } from "../../stores/pod";
import { useNarrow } from "../../composables/useNarrow";
import { useTmStore } from "../../stores/timemachine";
import { useUpfStore } from "../../stores/upf";
import { trashName } from "../../utils/conflict";
import { CHOICE_LABEL, conflictLabel, nameDir } from "../../utils/upf";
import PrecommitModal from "../commit/PrecommitModal.vue";
import Btn from "../ui/Btn.vue";
import "../../styles/preflight.css";

/** 更新完成后的结果说明：每个两边都改过的文件落在哪里、为什么；撤销这次更新。 */
const upf = useUpfStore();
const pod = usePodStore();
const tm = useTmStore();
const router = useRouter();
const narrow = useNarrow();

const run = computed(() => (upf.result.open ? upf.lastRun[upf.result.path] ?? null : null));
const res = computed(() => run.value?.res ?? null);
const conflicts = computed(() => res.value?.still_conflicted.length ?? 0);

type Out = { path: string; tag: string; tone: "mine" | "srv" | "conf" | "neu"; text: string; conflict: boolean; trashed?: boolean };
const rows = computed<Out[]>(() => {
  const r = run.value;
  if (!r) return [];
  const same = (a: string, b: string) => a.replace(/\\/g, "/") === b;
  return r.pf.files.map((f) => {
    const c = r.choices[f.path];
    const v = f.incoming[0] ? `r${f.incoming[0].revision}` : t("服务器");
    if (r.res.still_conflicted.some((x) => same(x, f.path))) {
      return {
        path: f.path,
        tag: conflictLabel(f),
        tone: "conf" as const,
        text: c === "local" ? t("svn 不能自动采用本地版本，冲突保留，请在冲突页处理") : c === "server" ? t("没能换成服务器的版本，请在冲突页处理") : t("到冲突页处理"),
        conflict: true,
      };
    }
    if (r.res.kept_local.some((x) => same(x, f.path))) return { path: f.path, tag: t("以本地为准"), tone: "mine" as const, text: t("保留了你的整个文件，提交时会撤掉 {v} 的改动", { v }), conflict: false };
    if (r.res.took_server.some((x) => same(x, f.path))) return { path: f.path, tag: t("以服务器为准"), tone: "srv" as const, text: f.hint === "property" || f.hint === "local_delete_server_edit" ? t("已换成 {v} 的内容", { v }) : t("已换成 {v} 的内容，你的版本在{trashName}里", { v, trashName: trashName() }), conflict: false, trashed: f.hint !== "property" && f.hint !== "local_delete_server_edit" };
    return { path: f.path, tag: c === "later" ? t("已合并") : CHOICE_LABEL[c], tone: "neu" as const, text: c === "later" ? t("照常更新，没有冲突") : "", conflict: false };
  });
});
const sub = computed(() => {
  const r = res.value;
  const run0 = run.value;
  if (!r || !run0) return "";
  const n = run0.pf.files.length;
  const c = { local: r.kept_local.length, server: r.took_server.length };
  const parts: string[] = [];
  if (c.local) parts.push(t("以本地为准 {local} 个", { local: c.local }));
  if (c.server) parts.push(t("以服务器为准 {server} 个", { server: c.server }));
  const rest = conflicts.value ? t("还有 {n} 个冲突", { n: conflicts.value }) : t("没有冲突");
  const p = { base: run0.pf.base, n };
  const main = parts.length ? t("更新前 r{base}。两边都改过的 {n} 个文件：{parts}。", { ...p, parts: clauses(parts) }) : t("更新前 r{base}。两边都改过的 {n} 个文件。", p);
  return [main, t("{rest}。", { rest })].join(getLang() === "en" ? " " : "");
});
const notes = computed(() => res.value?.notes ?? []);

function close() {
  upf.closeResult();
}
function goConflicts() {
  close();
  void router.push("/conflict");
}
/** macOS 的废纸篓是 ~/.Trash，直接打开；Windows 的回收站没有普通路径，不给这个按钮。 */
const canTrash = computed(() => platformName.value === "macos");
async function showTrash() {
  const failed = (sub: string) => pod.result({ wcPath: null, tone: "err", title: () => t("没能打开{trashName}", { trashName: trashName() }), sub, persistent: true });
  try {
    const home = await appPath("home");
    const msg = home ? await openPath(`${home}/.Trash`) : t("找不到个人文件夹");
    if (msg) failed(msg);
  } catch (e) {
    failed(toCommandError(e).message.split("\n")[0]);
  }
}
function undo() {
  const id = res.value?.snapshot_id;
  if (!id) return;
  close();
  void tm.openDrawer({ snapId: id, step: "undo" });
}
</script>

<template>
  <PrecommitModal :open="upf.result.open && !!run" :title="t('已更新到 r{n}', { n: res?.revision ?? '' })" :sub="sub" :tone="conflicts ? 'warn' : 'info'" :width="narrow ? 680 : 720" :narrow="narrow" card-class="upfr" closable @close="close">
    <template #icon><TriangleAlert v-if="conflicts" class="ic" /><CircleCheck v-else class="ic" /></template>
    <div class="upf-rb">
      <div v-for="o in rows" :key="o.path" class="upf-o">
        <span :class="['badge', o.conflict ? 'C' : 'M']">{{ o.conflict ? "C" : "M" }}</span>
        <span class="upf-n"><span class="upf-nm" :title="o.path">{{ nameDir(o.path).name }}</span><span class="upf-dir">{{ nameDir(o.path).dir ? `\u200e${nameDir(o.path).dir}\u200e` : "" }}</span></span>
        <span :class="['upf-ot', o.tone]">{{ o.tag }}</span>
        <span class="upf-otx">{{ o.text }}</span>
        <span class="upf-oa"><Btn v-if="o.conflict" variant="out" size="xs" @click="goConflicts"><GitMerge /><span>{{ t('去解决') }}</span></Btn><Btn v-else-if="o.trashed && canTrash" variant="ghost" size="xs" @click="showTrash"><FolderOpen /><span>{{ t('在{trashName}中显示', { trashName: trashName() }) }}</span></Btn></span>
      </div>
      <div v-for="n in notes" :key="n.path + n.message" class="upf-note"><TriangleAlert /><span><b>{{ nameDir(n.path).name }}</b>{{ t('：', { ctx: 'label' }) }}{{ n.message }}</span></div>
      <div v-if="res && res.plain_updated" class="upf-oth">{{ t('另外 {plain_updated} 个文件只有服务器改过，已照常更新。', { plain_updated: res.plain_updated }) }}</div>
    </div>
    <template #footer>
      <div class="upf-foot">
        <div class="upf-fl">
          <div class="upf-fn"><Archive /><span>{{ t('更新前的样子存在时光机里。') }}</span></div>
          <Btn v-if="res?.snapshot_id" variant="ghost" @click="undo"><Undo2 />{{ t('撤销这次更新') }}</Btn>
        </div>
        <div class="upf-fr">
          <Btn v-if="conflicts" variant="primary" data-autofocus @click="goConflicts">{{ t('去解决 {conflicts} 个冲突', { conflicts }) }}</Btn>
          <Btn v-else variant="primary" data-autofocus @click="close">{{ t('完成') }}</Btn>
        </div>
      </div>
    </template>
  </PrecommitModal>
</template>
