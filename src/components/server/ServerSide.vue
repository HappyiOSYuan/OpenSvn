<script setup lang="ts">
import { Database, LayoutDashboard, Monitor, Plus, Server, ShieldCheck, Users } from "lucide-vue-next";
import { computed, onMounted, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useServerStore } from "../../stores/server";
import { useVerifyStore } from "../../stores/verify";
import type { ServerNode } from "../../api/types";
import Btn from "../ui/Btn.vue";
import { t } from "../../i18n";

/** 侧栏（服务端模式）：每个节点一张卡（本机在前），当前节点展开成概览 + 仓库列表 + 新建仓库。 */
const sv = useServerStore();
const route = useRoute();
const router = useRouter();

onMounted(() => {
  // A page of another node loads it itself; loading the current one as well would race with it.
  if (!sv.loaded && (!route.params.node || route.params.node === sv.nodeId)) void sv.load();
});

// 账号数、检查状态：节点能读了就取一次
const verify = useVerifyStore();
watch(
  () => (sv.loaded && sv.canManageRepos && sv.nodeConn === "ok" ? sv.nodeId : ""),
  (node) => {
    if (!node) return;
    if (!sv.users) void sv.loadUsers().catch(() => {});
    verify.listen();
    void verify.refresh(node).catch(() => {});
  },
  { immediate: true },
);
/** "run" while a check is running, "bad" when a repository has problems. */
const checkDot = computed(() => {
  if (verify.running.some((c) => c.node === sv.nodeId)) return "run";
  return sv.repos.some((r) => verify.resultOf(sv.nodeId, r.name)?.ok === false) ? "bad" : "";
});
const goPage = (page: "people" | "verify") => void router.push(`/server/${encodeURIComponent(sv.nodeId)}/${page}`);

const HUE_LOCAL = 176;
const HUE_REMOTE = 330;
const cards = computed(() => [...sv.nodes].sort((a, b) => Number(b.kind === "local") - Number(a.kind === "local")));
const isCur = (n: ServerNode) => n.id === sv.nodeId;

/** [dot kind, label, connecting] of a node card. */
function stateOf(n: ServerNode): [string, string, boolean?] {
  if (n.kind === "ssh") {
    const c = sv.connOf(n.id);
    if (isCur(n) && !sv.loaded) return ["off", t("正在连接"), true];
    if (c === "idle") return ["off", t("未连接")];
    return c === "ok" ? ["", t("已连接")] : c === "down" ? ["bad", t("连不上")] : ["off", t("正在连接"), true];
  }
  if (!isCur(n)) return ["off", ""];
  switch (sv.localState) {
    case "running":
    case "external":
      return ["", t("运行中")];
    case "nf":
      return ["bad", t("未安装")];
    case "busy":
      return ["bad", t("端口占用")];
    case "setup":
      return ["off", t("未设置")];
    case "starting":
      return ["off", t("正在启动")];
    case "loading":
      return ["off", ""];
    default:
      return ["off", t("已停止")];
  }
}
const dotColor = (k: string) => (k === "bad" ? "var(--c-conf)" : k === "off" ? "var(--c-unv)" : "var(--c-ok)");
function subOf(n: ServerNode): string {
  if (n.kind === "ssh") return `${n.user ?? ""}@${n.host ?? ""}`;
  return isCur(n) && ["nf", "setup", "loading"].includes(sv.localState) ? t("本机") : t("本机  端口 {port}", { port: n.port ?? 3690 });
}
const listRepos = computed(() => sv.canManageRepos);
const onOverview = computed(() => route.name === "server");
const curRepo = computed(() => (route.name === "server-repo" ? String(route.params.name) : null));
const goNode = (id: string) => void router.push(`/server/${encodeURIComponent(id)}`);
const go = (name: string) => void router.push(`/server/${encodeURIComponent(sv.nodeId)}/repo/${encodeURIComponent(name)}`);
</script>

<template>
  <div class="side-body side-sw-in">
    <div class="side-h">
      <span>{{ t("服务端节点") }}</span>
      <Btn variant="ghost" size="sm" icon :title="t('添加远程节点（SSH）')" :aria-label="t('添加远程节点')" @click="sv.dlg = { kind: 'nodeForm' }"><Plus /></Btn>
    </div>
    <div class="wcs">
      <div v-for="n in cards" :key="n.id" :class="['wc', { cur: isCur(n) }]" :style="{ '--wh': n.kind === 'ssh' ? HUE_REMOTE : HUE_LOCAL, '--wsc': 1 }">
        <button type="button" class="wc-row" :title="`${n.name}  ${stateOf(n)[1]}`" :aria-current="isCur(n)" @click="goNode(n.id)">
          <span :class="['wc-tile', { off: stateOf(n)[0] === 'off', busy: stateOf(n)[2] }]"><component :is="n.kind === 'ssh' ? Server : Monitor" class="ic" /><svg class="busy-ring" viewBox="0 0 32 32" aria-hidden="true"><rect class="trk" x="1" y="1" width="30" height="30" rx="10" /><rect class="arc" x="1" y="1" width="30" height="30" rx="10" pathLength="100" /></svg></span>
          <span class="nd-dot" :style="{ background: dotColor(stateOf(n)[0]) }" />
          <span class="wc-t">
            <div class="wc-n">{{ n.name }}</div>
            <div class="wc-b">{{ subOf(n) }}</div>
          </span>
          <span class="wc-badges"><span class="nd-st">{{ stateOf(n)[1] }}</span></span>
        </button>
        <div class="wc-nav">
          <div>
            <template v-if="isCur(n)">
              <button type="button" :class="['nv', { on: onOverview }]" :title="t('概览')" @click="goNode(n.id)"><LayoutDashboard class="ic" /><span>{{ t("概览") }}</span></button>
              <template v-if="listRepos">
                <button type="button" :class="['nv', { on: route.name === 'server-people' }]" :title="t('账号与权限')" @click="goPage('people')">
                  <Users class="ic" /><span>{{ t("账号与权限") }}</span><span v-if="sv.users" class="ct">{{ sv.users.users.length }}</span>
                </button>
                <button type="button" :class="['nv nv-check', { on: route.name === 'server-verify' }]" :title="checkDot === 'run' ? t('仓库检查（正在检查）') : checkDot ? t('仓库检查（有仓库发现问题）') : t('仓库检查')" :aria-label="checkDot === 'run' ? t('仓库检查（正在检查）') : checkDot ? t('仓库检查（有仓库发现问题）') : t('仓库检查')" @click="goPage('verify')">
                  <ShieldCheck class="ic" /><span>{{ t("仓库检查") }}</span><i v-if="checkDot" :class="['nv-dot', checkDot]" /><span v-if="sv.repos.length" class="ct">{{ sv.repos.length }}</span>
                </button>
              </template>
              <div v-if="sv.repos.length && listRepos" class="nv-sec"><span>{{ t("仓库", { ctx: "heading" }) }}</span><span class="ct">{{ sv.repos.length }}</span></div>
              <template v-if="listRepos">
                <button
                  v-for="r in sv.repos"
                  :key="r.name"
                  type="button"
                  :class="['nv repo', { on: curRepo === r.name, 'repo-new': sv.newRepoName === r.name }]"
                  :title="r.name"
                  @click="go(r.name)"
                >
                  <Database class="ic" /><span class="mono-ic">{{ r.name.slice(0, 2) }}</span><span class="ell" style="flex: 1; min-width: 0; text-align: left">{{ r.name }}</span><span class="ct mono">{{ r.youngest != null ? `r${r.youngest}` : "" }}</span>
                </button>
                <button type="button" class="nv add" :title="t('新建仓库')" @click="sv.dlg = { kind: 'newRepo' }"><Plus class="ic" /><span>{{ t("新建仓库") }}</span></button>
              </template>
            </template>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
