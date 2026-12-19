<script setup lang="ts">
import { Database, LayoutDashboard, Monitor, Plus } from "lucide-vue-next";
import { computed, onMounted } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useServerStore } from "../../stores/server";

/** 侧栏（服务端模式）：只有本机节点的一张卡，当前节点展开成概览 + 仓库列表 + 新建仓库。 */
const sv = useServerStore();
const route = useRoute();
const router = useRouter();

onMounted(() => {
  if (!sv.loaded) void sv.load();
});

const st = computed<[string, string]>(() => {
  switch (sv.localState) {
    case "running":
    case "external":
      return ["", "运行中"];
    case "nf":
      return ["bad", "未安装"];
    case "busy":
      return ["bad", "端口占用"];
    case "setup":
      return ["off", "未设置"];
    case "starting":
      return ["off", "正在启动"];
    case "loading":
      return ["off", ""];
    default:
      return ["off", "已停止"];
  }
});
const dotColor = computed(() => (st.value[0] === "bad" ? "var(--c-conf)" : st.value[0] === "off" ? "var(--c-unv)" : "var(--c-ok)"));
const sub = computed(() => (["nf", "setup", "loading"].includes(sv.localState) ? "本机" : `本机  端口 ${sv.node?.port ?? 3690}`));
const onOverview = computed(() => route.name === "server");
const curRepo = computed(() => (route.name === "server-repo" ? String(route.params.name) : null));
const go = (name: string) => void router.push(`/server/repo/${encodeURIComponent(name)}`);
</script>

<template>
  <div class="side-body side-sw-in">
    <div class="side-h"><span>服务端节点</span></div>
    <div class="wcs">
      <div class="wc cur" style="--wh: 176; --wsc: 1">
        <button type="button" class="wc-row" :title="`${sv.node?.name ?? '这台电脑'}  ${st[1]}`" @click="router.push('/server')">
          <span :class="['wc-tile', { off: st[0] === 'off' }]"><Monitor class="ic" /></span>
          <span class="nd-dot" :style="{ background: dotColor }" />
          <span class="wc-t">
            <div class="wc-n">{{ sv.node?.name ?? "这台电脑" }}</div>
            <div class="wc-b">{{ sub }}</div>
          </span>
          <span class="wc-badges"><span class="nd-st">{{ st[1] }}</span></span>
        </button>
        <div class="wc-nav">
          <div>
            <button type="button" :class="['nv', { on: onOverview }]" title="概览" @click="router.push('/server')"><LayoutDashboard class="ic" /><span>概览</span></button>
            <div v-if="sv.repos.length && sv.canManageRepos" class="nv-sec"><span>仓库</span><span class="ct">{{ sv.repos.length }}</span></div>
            <template v-if="sv.canManageRepos">
              <button
                v-for="r in sv.repos"
                :key="r.name"
                type="button"
                :class="['nv repo', { on: curRepo === r.name, 'repo-new': sv.newRepoName === r.name }]"
                :title="r.name"
                @click="go(r.name)"
              >
                <Database class="ic" /><span class="mono-ic">{{ r.name.slice(0, 2) }}</span><span class="ell" style="flex: 1">{{ r.name }}</span><span class="ct mono">{{ r.youngest != null ? `r${r.youngest}` : "" }}</span>
              </button>
              <button type="button" class="nv add" title="新建仓库" @click="sv.dlg = { kind: 'newRepo' }"><Plus class="ic" /><span>新建仓库</span></button>
            </template>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
