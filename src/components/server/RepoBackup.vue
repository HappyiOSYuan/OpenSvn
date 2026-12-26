<script setup lang="ts">
import { ArchiveRestore, CalendarClock, Copy, CircleAlert, CircleCheck, DatabaseBackup, Ellipsis, ChevronDown, ChevronRight, Folder, FolderOpen, HardDriveUpload, History, LoaderCircle, RefreshCw, ShieldCheck, Square, Trash2 } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useVerifyStore } from "../../stores/verify";
import { checkedAt, checkPct, checkText } from "../../utils/verify";
import VerifyError from "./VerifyError.vue";
import { openDialog, revealInFolder } from "../../api/bridge";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import type { BackupEntry } from "../../api/types";
import { copyText } from "../../utils/clipboard";
import { formatBytes, relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import PopMenu from "./PopMenu.vue";
import SvSkeleton from "./SvSkeleton.vue";
import ErrNote from "./ErrNote.vue";
import ServerSchedule from "./ServerSchedule.vue";
import { useScheduleStore } from "../../stores/schedule";
import "../../styles/dump.css";
import { t } from "../../i18n";

const sv = useServerStore();
// 每份完整备份可以单独检查；同一个仓库和它的备份一次只能查一个
const verify = useVerifyStore();
watch(
  () => [sv.nodeId, sv.curRepo],
  () => {
    verify.listen();
    void verify.refresh(sv.nodeId).catch(() => {});
  },
  { immediate: true },
);
const why = computed(() => (sv.curRepo ? verify.blockedWhy(sv.nodeId, sv.curRepo) : ""));
const rows = computed(() => {
  const repo = sv.curRepo ?? "";
  const c = verify.checkOf(sv.nodeId, repo);
  return sv.backups.map((b) => ({ b, run: c?.id === b.id ? c : null, result: verify.resultOf(sv.nodeId, repo, b.id) }));
});
const openErr = ref(new Set<string>());
function toggleErr(id: string) {
  const next = new Set(openErr.value);
  if (!next.delete(id)) next.add(id);
  openErr.value = next;
}
const startCheck = (id: string) => sv.curRepo && void verify.start(sv.nodeId, sv.curRepo, id);
const cancelCheck = () => sv.curRepo && void verify.cancel(sv.nodeId, sv.curRepo);
const sched = computed(() => sv.node?.schedule);
// 远程节点可以把定时备份装到服务器上；默认按服务器上装没装来选
const schedStore = useScheduleStore();
const remoteState = computed(() => schedStore.of(sv.nodeId));
const exec = computed(() => (!sv.isRemote ? "client" : (remoteState.value.exec ?? (remoteState.value.status?.installed ? "server" : "client"))));
const reading = computed(() => sv.isRemote && !remoteState.value.status && remoteState.value.loading && remoteState.value.exec === null);
const EXEC = [
  { value: "client" as const, get label() { return t("由这台电脑执行"); } },
  { value: "server" as const, get label() { return t("由服务器执行"); } },
];
function setExec(v: "client" | "server") {
  // 服务器上已经装了：先停用（要确认），停用后才回到这台电脑执行
  if (v === "client" && remoteState.value.status?.installed) schedStore.dlg = { node: sv.nodeId, kind: "disable" };
  else schedStore.patch(sv.nodeId, { exec: v });
}
watch(
  () => [sv.nodeId, sv.isRemote, sv.node?.backup_dir] as const,
  ([node, remote]) => {
    if (remote) void schedStore.load(node);
  },
  { immediate: true },
);
const finder = computed(() => (platformName.value === "windows" ? t("资源管理器") : t("访达")));
const SCHED = [
  { value: "off", get label() { return t("不定时"); } },
  { value: "day", get label() { return t("每天"); } },
  { value: "week", get label() { return t("每周"); } },
];
// 0 是周日，界面从周一排起
const WEEK = computed<[number, string, string][]>(() => [
  [1, t("一", { ctx: "weekday" }), t("周一")],
  [2, t("二", { ctx: "weekday" }), t("周二")],
  [3, t("三", { ctx: "weekday" }), t("周三")],
  [4, t("四", { ctx: "weekday" }), t("周四")],
  [5, t("五", { ctx: "weekday" }), t("周五")],
  [6, t("六", { ctx: "weekday" }), t("周六")],
  [0, t("日", { ctx: "weekday" }), t("周日")],
]);
const days = computed(() => sched.value?.weekdays ?? []);
function setMode(v: string) {
  if (v === "off") return sv.setSchedule({ enabled: false });
  if (v === "day") return sv.setSchedule({ enabled: true, weekdays: [] });
  return sv.setSchedule({ enabled: true, weekdays: days.value.length ? days.value : [1] });
}
function toggleDay(d: number) {
  const cur = days.value;
  const next = cur.includes(d) ? cur.filter((x) => x !== d) : [...cur, d];
  // 至少留一天；选满七天就是每天
  if (!next.length) return;
  return sv.setSchedule({ weekdays: next.length === 7 ? [] : next });
}
const KEEP = [
  { value: "7", get label() { return t("最近 7 份"); } },
  { value: "14", get label() { return t("14 份"); } },
  { value: "0", get label() { return t("全部"); } },
];
const schedVal = computed(() => (!sched.value?.enabled ? "off" : days.value.length ? "week" : "day"));
const keepVal = computed(() => String(sched.value?.keep ?? 7));
const HOW: Record<string, string> = {
  get manual() { return t("手动"); },
  get scheduled() { return t("定时"); },
  get "before-restore"() { return t("恢复前"); },
  get "before-delete"() { return t("删除前"); },
};
const when = (t: number | null) => (t ? relativeDateTime(new Date(t * 1000).toISOString()) : "");
async function pickDir() {
  const p = await openDialog({ directory: true, title: t("选择备份目录"), defaultPath: sv.node?.backup_dir });
  if (typeof p === "string") await sv.setBackupDir(p);
}
const running = computed(() => sv.bakRunning !== null);
const runText = computed(() => (typeof sv.bakRunning === "object" && sv.bakRunning ? sv.bakRunning.line : ""));
const moreItems = computed(() => [
  sv.isRemote ? { key: "reveal", label: t("复制服务器上的路径"), icon: Copy } : { key: "reveal", label: t("在{app}中显示", { app: finder.value }), icon: FolderOpen },
  { type: "sep" as const },
  { key: "del", label: t("删除这份备份"), icon: Trash2, red: true },
]);
function onMore(b: { path: string }, k: string) {
  if (k === "reveal") void (sv.isRemote ? copyText(b.path) : revealInFolder(b.path));
  else sv.dlg = { kind: "bakDelete", entry: b as BackupEntry };
}
const editingDir = ref(false);
const dirText = ref("");
function startDir() {
  if (!sv.isRemote) return void pickDir();
  dirText.value = sv.node?.backup_dir ?? "";
  editingDir.value = true;
}
async function saveDir() {
  const v = dirText.value.trim();
  editingDir.value = false;
  if (v && v !== sv.node?.backup_dir) {
    try {
      await sv.setBackupDir(v);
    } catch (e) {
      sv.failPod("srv-err", () => t("没能更改备份目录"), e);
    }
  }
}
</script>

<template>
  <div :class="['paper', { 'bk-scroll': exec === 'server' }]" style="flex: 1">
    <div class="bk-top">
      <span class="li-ic pri" style="width: 34px; height: 34px; border-radius: 10px"><DatabaseBackup /></span>
      <span class="t"><b>{{ t("备份 {name}", { name: sv.curRepo ?? "" }) }}</b><span>{{ t("用 svnadmin hotcopy 完整复制仓库，连同钩子和 conf 里的 passwd、authz。恢复时把目录整个换回去，几十秒就能完成") }}</span></span>
      <Btn variant="primary" :loading="running" @click="sv.backupNow()"><HardDriveUpload v-if="!running" class="ic sm inv" />{{ running ? t("正在备份…") : t("立即备份") }}</Btn>
    </div>
    <div class="bk-node-head">
      <h4><CalendarClock />{{ t("定时自动备份") }}</h4>
      <span class="bk-scope" :title="t('对整个节点「{node}」的全部 {n} 个仓库生效', { node: sv.node?.name ?? '', n: sv.repos.length })">{{ t("对整个节点「{node}」的全部 {n} 个仓库生效", { node: sv.node?.name ?? "", n: sv.repos.length }) }}</span>
      <span class="sp" />
      <Seg v-if="sv.isRemote && !reading" :model-value="exec" :options="EXEC" @update:model-value="(v) => setExec(v as 'client' | 'server')" />
      <span v-else-if="!sv.isRemote" class="tag neu">{{ t("本机节点由这台电脑执行") }}</span>
    </div>
    <div v-if="reading" class="ds-body"><span class="sv-fh">{{ t("正在读取服务器上的定时备份状态…") }}</span></div>
    <div v-if="remoteState.error && sv.isRemote" class="ds-body">
      <ErrNote :title="t('读不到服务器上的定时备份状态')" :text="remoteState.error.message" />
      <div><Btn variant="out" size="sm" :loading="remoteState.loading" @click="schedStore.load(sv.nodeId)"><RefreshCw class="ic sm" />{{ t("重试") }}</Btn></div>
    </div>
    <ServerSchedule v-if="exec === 'server' && !reading && remoteState.status" @client="setExec('client')">
      <template #dir>
        <div v-if="editingDir" class="v"><input v-model="dirText" class="input mono" style="height: 28px; flex: 1; min-width: 0" type="text" spellcheck="false" :aria-label="t('服务器上的备份目录')" data-autofocus @keydown.enter.prevent="saveDir" @keydown.esc.stop="editingDir = false" /><Btn variant="link" size="xs" @click="saveDir">{{ t("保存") }}</Btn></div>
        <div v-else class="v"><span class="mono">{{ sv.node?.backup_dir }}</span><Btn variant="link" size="xs" @click="startDir">{{ t("更改") }}</Btn></div>
      </template>
    </ServerSchedule>
    <div v-if="exec === 'client' && !reading" class="bk-set">
      <div>
        <div class="l"><Folder class="ic sm" />{{ t("备份目录") }}</div>
        <div v-if="editingDir" class="v"><input v-model="dirText" class="input mono" style="height: 28px; flex: 1; min-width: 0" type="text" spellcheck="false" :aria-label="t('服务器上的备份目录')" data-autofocus @keydown.enter.prevent="saveDir" @keydown.esc.stop="editingDir = false" /><Btn variant="link" size="xs" @click="saveDir">{{ t("保存") }}</Btn></div>
        <div v-else class="v"><span class="mono">{{ sv.node?.backup_dir }}</span><Btn variant="link" size="xs" @click="startDir">{{ t("更改") }}</Btn></div>
        <div class="sub">{{ t("每个仓库一个子目录，每份备份是仓库的完整副本。") }}</div>
      </div>
      <div>
        <div class="l"><CalendarClock class="ic sm" />{{ t("定时备份") }}</div>
        <div class="v">
          <Seg :model-value="schedVal" :options="SCHED" @update:model-value="(v) => setMode(String(v))" />
          <input v-if="sched?.enabled" class="input mono" style="width: 92px; height: 28px" type="time" :value="sched.time" :aria-label="t('备份时间')" @change="sv.setSchedule({ time: ($event.target as HTMLInputElement).value })" />
        </div>
        <div v-if="schedVal === 'week'" class="v" style="margin-top: 6px"><span class="wk" role="group" :aria-label="t('星期')"><button v-for="[d, l, full] in WEEK" :key="d" type="button" :class="{ on: days.includes(d) }" :aria-pressed="days.includes(d)" :title="full" @click="toggleDay(d)">{{ l }}</button></span></div>
        <div class="sub">{{ t("只在 OpenSvn 运行时生效。到点时没打开，会在下次打开时补做一次。") }}</div>
      </div>
      <div>
        <div class="l"><History class="ic sm" />{{ t("保留") }}</div>
        <div class="v"><Seg :model-value="keepVal" :options="KEEP" @update:model-value="(v) => sv.setSchedule({ keep: Number(v) })" /></div>
        <div class="sub">{{ t("超出的从最早的开始删。手动备份不计入，不会被自动删。") }}</div>
      </div>
    </div>
    <div :class="{ 'bk-list': exec !== 'server' }">
      <table class="tbl">
        <thead><tr><th>{{ t("时间") }}</th><th class="r">{{ t("版本") }}</th><th class="r hide-min">{{ t("大小") }}</th><th class="hide-min">{{ t("方式") }}</th><th>{{ t("复制") }}</th><th>{{ t("完整性检查") }}</th><th class="r" /></tr></thead>
        <tbody>
          <tr v-if="running" class="run">
            <td>{{ t("现在") }}</td><td class="r num" /><td class="r num hide-min" /><td class="hide-min">{{ t("手动") }}</td>
            <td><span class="st-ok" style="color: var(--pri-ink)"><LoaderCircle class="ic spin" />{{ runText ? t("正在复制：{text}", { text: runText.slice(0, 40) }) : t("正在复制") }}</span></td><td /><td />
          </tr>
          <SvSkeleton v-if="!sv.backupsLoaded" kind="backups" />
          <template v-for="{ b, run, result } in rows" :key="b.id">
          <tr :class="{ new: sv.freshBackup === b.id, dim: !b.ok, run: !!run }" :data-backup="b.id">
            <td>{{ when(b.time) }}</td>
            <td class="r num">{{ b.ok && b.revision != null ? `r${b.revision}` : "" }}</td>
            <td class="r num hide-min">{{ b.ok ? formatBytes(b.size_bytes) : "" }}</td>
            <td class="hide-min">{{ HOW[b.how] ?? t("手动") }}</td>
            <td>
              <span v-if="b.ok" class="st-ok"><CircleCheck class="ic" />{{ t("完整") }}</span>
              <span v-else class="st-bad" role="button" style="cursor: pointer" @click="sv.dlg = { kind: 'bakWhy', entry: b }"><CircleAlert class="ic" />{{ t("没有完成：{error}", { error: (b.error ?? "").split("\n")[0].slice(0, 24) }) }}</span>
            </td>
            <td>
              <span v-if="!b.ok" class="vf-muted">{{ t("备份未完成") }}</span>
              <div v-else-if="run" class="prog-wrap">
                <div class="prog-meta"><span>{{ run.cancelling ? t("正在取消") : checkText(run) }}</span><span v-if="checkPct(run) !== null">{{ checkPct(run) }}%</span></div>
                <div :class="['prog-track', { ind: checkPct(run) === null }]"><div class="prog-fill" :style="{ width: `${checkPct(run) ?? 30}%` }" /></div>
              </div>
              <span v-else-if="result?.ok" class="st-ok"><CircleCheck class="ic" />{{ t("完好（{when}）", { when: checkedAt(result) }) }}</span>
              <button v-else-if="result" type="button" class="vf-bad" :aria-expanded="openErr.has(b.id)" @click="toggleErr(b.id)">
                <CircleAlert class="ic" /><span>{{ !result.failed_revisions.length ? t("有问题") : result.failed_revisions.length > 1 ? t("有问题（r{rev} 等）", { rev: result.failed_revisions[0] }) : t("有问题（r{rev}）", { rev: result.failed_revisions[0] }) }}</span><ChevronDown v-if="openErr.has(b.id)" class="ic" /><ChevronRight v-else class="ic" />
              </button>
              <span v-else class="vf-muted">{{ t("未检查") }}</span>
            </td>
            <td class="r">
              <span class="row-acts">
                <template v-if="b.ok">
                  <Btn v-if="run" variant="red-soft" size="xs" :disabled="run.cancelling" @click="cancelCheck"><Square class="ic" />{{ t("取消") }}</Btn>
                  <span v-else :title="why"><Btn variant="out" size="xs" :disabled="!!why" @click="startCheck(b.id)"><RefreshCw v-if="result" class="ic" /><ShieldCheck v-else class="ic" />{{ result ? t("重新检查") : t("检查备份") }}</Btn></span>
                </template>
                <Btn v-if="b.ok" variant="out" size="xs" @click="sv.dlg = { kind: 'restore', entry: b }"><ArchiveRestore class="ic" />{{ t("恢复…") }}</Btn>
                <PopMenu :items="moreItems" align="right" :width="220" @pick="(k) => onMore(b, k)">
                  <template #default="{ toggle }"><Btn variant="ghost" size="xs" icon :title="t('更多')" :aria-label="t('更多')" @click="toggle"><Ellipsis class="ic" /></Btn></template>
                </PopMenu>
              </span>
            </td>
          </tr>
          <tr v-if="result && !result.ok && !run && openErr.has(b.id)" class="vf-detail">
            <td colspan="7"><VerifyError :title="t('备份 {when} 校验失败（svnadmin verify 原文）', { when: when(b.time) })" :result="result" /></td>
          </tr>
          </template>
        </tbody>
      </table>
      <div v-if="sv.backupsLoaded && !sv.backups.length && !running" class="li"><span class="t"><span>{{ t("这个仓库还没有备份。点「立即备份」做第一份。") }}</span></span></div>
    </div>
  </div>
</template>
