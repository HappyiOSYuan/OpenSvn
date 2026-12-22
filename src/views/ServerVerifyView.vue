<script setup lang="ts">
import { t } from "../i18n";
import { ChevronDown, ChevronRight, CircleAlert, CircleCheck, Clock, DatabaseBackup, LoaderCircle, Play, RefreshCw, Search, ShieldAlert, ShieldCheck, Square } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import NodeDown from "../components/server/NodeDown.vue";
import VerifyError from "../components/server/VerifyError.vue";
import Btn from "../components/ui/Btn.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { toCommandError } from "../api/svn";
import type { CommandError } from "../api/types";
import { useNodePage } from "../composables/useNodePage";
import { usePeopleStore } from "../stores/people";
import { useServerStore } from "../stores/server";
import { useVerifyStore } from "../stores/verify";
import { checkedAt, checkPct, checkText, failedText } from "../utils/verify";

const sv = useServerStore();
const verify = useVerifyStore();
const people = usePeopleStore();
const router = useRouter();

const loadedNode = ref("");
const loadError = ref<CommandError | null>(null);
async function load(node: string) {
  verify.listen();
  void people.loadNotes(node);
  loadError.value = null;
  try {
    await verify.refresh(node);
    loadedNode.value = node;
  } catch (e) {
    loadError.value = toCommandError(e);
  }
}
useNodePage((node) => void load(node));

const node = computed(() => sv.nodeId);
const notes = computed(() => people.notesOf(node.value).repos);
type State = "error" | "running" | "ok" | "never";
const rows = computed(() =>
  sv.repos.map((r) => {
    const c = verify.checkOf(node.value, r.name);
    const run = c && c.id === null ? c : null;
    const result = verify.resultOf(node.value, r.name);
    const state: State = run ? "running" : !result ? "never" : result.ok ? "ok" : "error";
    return { repo: r, note: notes.value[r.name] ?? "", run, result, state, queued: verify.queued(node.value, r.name), why: verify.blockedWhy(node.value, r.name) };
  }),
);
const CARDS: { value: State; label: string; icon: unknown; cls: string }[] = [
  { value: "error", get label() { return t("有问题"); }, icon: ShieldAlert, cls: "red" },
  { value: "running", get label() { return t("检查进行中"); }, icon: LoaderCircle, cls: "pri" },
  { value: "ok", get label() { return t("完好"); }, icon: CircleCheck, cls: "ok" },
  { value: "never", get label() { return t("从没检查过"); }, icon: Clock, cls: "" },
];
const count = (s: State) => rows.value.filter((r) => r.state === s).length;
const filter = ref<State | null>(null);
const query = ref("");
const shown = computed(() => {
  const q = query.value.trim().toLowerCase();
  return rows.value.filter((r) => (!filter.value || r.state === filter.value) && (!q || r.repo.name.toLowerCase().includes(q) || r.note.toLowerCase().includes(q)));
});
const unchecked = computed(() => rows.value.filter((r) => r.state === "never" && !r.queued).map((r) => r.repo.name));
const queueSize = computed(() => verify.queueSize(node.value));
const open = ref(new Set<string>());
function toggle(name: string) {
  const next = new Set(open.value);
  if (!next.delete(name)) next.add(name);
  open.value = next;
}
const goRepo = (name: string, tab: "info" | "bak") => {
  sv.tab = tab;
  void router.push(`/server/${encodeURIComponent(node.value)}/repo/${encodeURIComponent(name)}`);
};
</script>

<template>
  <div class="bar">
    <span class="crumb" @click="router.push(`/server/${encodeURIComponent(sv.nodeId)}`)">{{ sv.node?.name ?? t('这台电脑') }}</span><span class="crumb-sep">/</span>
    <span class="tile-s"><ShieldCheck /></span>
    <h1 style="font-size: 16px">{{ t("仓库检查") }}</h1>
    <span class="sub ell hide-min">{{ t("使用 svnadmin verify 逐版本校验数据完整性") }}</span>
    <span class="sp" />
    <Btn v-if="queueSize" variant="glass" size="sm" @click="verify.stopQueue(node)"><Square class="ic sm" />{{ t("停止排队（还有 {n} 个）", { n: queueSize }) }}</Btn>
    <Btn variant="primary" size="sm" :disabled="!unchecked.length || queueSize > 0 || loadedNode !== node" :title="unchecked.length ? t('从没检查过的仓库逐个排队检查') : t('没有从未检查过的仓库')" @click="verify.checkAll(node, unchecked)"><Play class="ic sm inv" />{{ t("检查未校验仓库") }}</Btn>
  </div>

  <NodeDown v-if="sv.isRemote && sv.loaded && sv.nodeConn === 'down'" />
  <div v-else-if="loadError" class="sv-scroll">
    <ErrorState :title="t('没能读取检查记录')" :detail="loadError.message"><Btn variant="primary" @click="load(node)"><RefreshCw class="ic sm inv" />{{ t("重新读取") }}</Btn></ErrorState>
  </div>
  <div v-else class="sv-tab vf-page">
    <div class="v-summary">
      <button v-for="card in CARDS" :key="card.value" type="button" :class="['v-stat', { on: filter === card.value }]" :aria-pressed="filter === card.value" :title="t('按「{label}」筛选，再次点击显示全部', { label: card.label })" @click="filter = filter === card.value ? null : card.value">
        <span :class="['li-ic', card.cls]"><component :is="card.icon" :class="['ic', { spin: card.value === 'running' && count('running') > 0 }]" /></span>
        <span><b>{{ loadedNode === node ? count(card.value) : "" }}</b><span class="v-stat-lbl">{{ card.label }}</span></span>
      </button>
    </div>

    <div class="paper vf-paper">
      <div class="ph">
        <h3>{{ filter ? t('{label}的仓库', { label: CARDS.find((c) => c.value === filter)?.label ?? '' }) : t('所有仓库检查') }}</h3>
        <span v-if="loadedNode === node" class="ct">{{ filter || query ? t('显示 {shown} / {n} 个仓库', { shown: shown.length, n: rows.length }) : t('共 {n} 个仓库', { n: rows.length }) }}</span>
        <Btn v-if="filter" variant="link" size="xs" @click="filter = null">{{ t("显示全部") }}</Btn>
        <span class="sp" />
        <label class="search-box vf-q"><Search class="ic" /><input v-model="query" class="input" type="text" spellcheck="false" :placeholder="t('搜索仓库或备注')" :aria-label="t('搜索仓库或备注')" /></label>
      </div>
      <div class="pp-scroll">
        <div v-if="loadedNode !== node" class="pp-sk" aria-busy="true"><Skeleton v-for="i in 8" :key="i" class="soft" :w="`${50 + (i % 4) * 11}%`" :h="14" /></div>
        <table v-else class="tbl vf-tbl">
          <thead><tr><th>{{ t("仓库与备注") }}</th><th class="r hide-min">{{ t("最新") }}</th><th>{{ t("检查状态与进度") }}</th><th class="hide-min">{{ t("上次检查") }}</th><th class="r">{{ t("操作") }}</th></tr></thead>
          <tbody>
            <template v-for="row in shown" :key="row.repo.name">
              <tr :class="{ run: row.run }" :data-repo="row.repo.name">
                <td>
                  <div class="vf-name">
                    <span :class="['li-ic', row.state === 'error' ? 'red' : row.state === 'ok' ? 'ok' : row.state === 'running' ? 'pri' : '']"><LoaderCircle v-if="row.run" class="ic spin" /><ShieldAlert v-else-if="row.state === 'error'" class="ic" /><ShieldCheck v-else class="ic" /></span>
                    <div><b class="mono ell" :title="row.repo.name">{{ row.repo.name }}</b><span class="ell" :title="row.note">{{ row.note || t('无备注') }}</span></div>
                  </div>
                </td>
                <td class="r mono hide-min">{{ row.repo.youngest != null ? `r${row.repo.youngest}` : "" }}</td>
                <td>
                  <div v-if="row.run" class="prog-wrap">
                    <div class="prog-meta"><span>{{ row.run.cancelling ? t('正在取消') : t('正在检查 {what}', { what: checkText(row.run) }) }}</span><span v-if="checkPct(row.run) !== null">{{ checkPct(row.run) }}%</span></div>
                    <div :class="['prog-track', { ind: checkPct(row.run) === null }]" role="progressbar" :aria-label="t('{name} 的检查进度', { name: row.repo.name })" :aria-valuenow="checkPct(row.run) ?? undefined"><div class="prog-fill" :style="{ width: `${checkPct(row.run) ?? 30}%` }" /></div>
                  </div>
                  <span v-else-if="row.queued" class="vf-muted">{{ t("排队中") }}</span>
                  <button v-else-if="row.state === 'error' && row.result" type="button" class="vf-bad" :aria-expanded="open.has(row.repo.name)" @click="toggle(row.repo.name)">
                    <CircleAlert class="ic" /><span>{{ t("发现问题（{what}）", { what: failedText(row.result) }) }}</span><ChevronDown v-if="open.has(row.repo.name)" class="ic" /><ChevronRight v-else class="ic" />
                  </button>
                  <span v-else-if="row.state === 'ok' && row.result" class="st-ok"><CircleCheck class="ic" />{{ t("完好（r0 至 r{rev}）", { rev: row.result.revisions }) }}</span>
                  <span v-else class="vf-muted">{{ t("从没检查过") }}</span>
                </td>
                <td class="vf-muted hide-min">{{ row.result ? checkedAt(row.result) : t('未记录') }}</td>
                <td class="r">
                  <span class="vf-acts">
                    <Btn v-if="row.run" variant="red-soft" size="xs" :disabled="row.run.cancelling" @click="verify.cancel(node, row.repo.name)"><Square class="ic" />{{ t("取消") }}</Btn>
                    <Btn v-else-if="row.queued" variant="out" size="xs" @click="verify.unqueue(node, row.repo.name)">{{ t("移出队列") }}</Btn>
                    <span v-else :title="row.why">
                      <Btn :variant="row.state === 'never' ? 'primary' : 'out'" size="xs" :disabled="!!row.why" @click="verify.start(node, row.repo.name)">
                        <Play v-if="row.state === 'never'" class="ic inv" /><RefreshCw v-else class="ic" />{{ row.state === "never" ? t('开始检查') : t('重新检查') }}
                      </Btn>
                    </span>
                    <Btn variant="ghost" size="xs" class="hide-min" @click="goRepo(row.repo.name, 'info')">{{ t("概况") }}</Btn>
                  </span>
                </td>
              </tr>
              <tr v-if="row.state === 'error' && row.result && open.has(row.repo.name)" class="vf-detail">
                <td colspan="5">
                  <VerifyError :title="t('{name} 校验出错（svnadmin verify 原文）', { name: row.repo.name })" :result="row.result">
                    <Btn variant="out" size="xs" @click="goRepo(row.repo.name, 'bak')"><DatabaseBackup class="ic" />{{ t("查看备份") }}</Btn>
                  </VerifyError>
                </td>
              </tr>
            </template>
          </tbody>
        </table>
        <div v-if="loadedNode === node && !shown.length" class="empty-box">
          <h4>{{ rows.length ? t('没有符合条件的仓库') : t('这个节点还没有仓库') }}</h4>
          <Btn v-if="rows.length" variant="out" size="sm" @click="((filter = null), (query = ''))">{{ t("显示全部") }}</Btn>
        </div>
      </div>
    </div>
  </div>
</template>

<style>
/* English is longer than Chinese: these rules only apply to it. */
html[lang="en"] .vf-tbl .vf-name > div { max-width: 180px; }
html[lang="en"] .app.small .vf-tbl .vf-name > div { max-width: 150px; }
html[lang="en"] .vf-tbl :is(th, td) { white-space: normal; }
html[lang="en"] .vf-tbl .vf-acts { flex-wrap: wrap; justify-content: flex-end; }
</style>
