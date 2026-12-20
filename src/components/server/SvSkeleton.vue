<script setup lang="ts">
import Skeleton from "../ui/Skeleton.vue";

/** Loading placeholders of the server pages, built on the same containers and row sizes as the loaded content.
 *  overview: whole node overview; repo: repository page; people: user list rows; matrix: permission table;
 *  hook: hook form sections; hook-chain: hook preview; backups: backup table rows. */
withDefaults(defineProps<{ kind: "overview" | "repo" | "people" | "matrix" | "hook" | "hook-chain" | "backups" }>(), {});
const FACTS = [94, 79, 227, 89];
const REPOS = [
  [96, 190],
  [116, 214],
  [104, 176],
];
const KV = [150, 190, 170, 130, 60, 220, 90];
</script>

<template>
  <!-- 概览：状态卡 + 仓库表 + 最近备份 -->
  <div v-if="kind === 'overview'" class="sv-in" aria-busy="true" aria-hidden="true">
    <div class="svc">
      <div class="svc-top">
        <div class="svc-main">
          <div class="svc-st svs-st"><Skeleton :w="10" :h="10" class="svs-dot" /><Skeleton :w="190" :h="18" /></div>
          <p class="svc-sub svs-l18"><Skeleton class="soft" :w="300" :h="11" /></p>
          <div class="svc-facts"><Skeleton v-for="w in FACTS" :key="w" :w="w" :h="26" class="svs-chip" /></div>
          <div class="svc-acts svs-acts"><Skeleton shape="pill" :w="78" :h="30" /><Skeleton class="soft" :w="150" :h="12" /></div>
        </div>
        <div class="addr">
          <div v-for="i in 2" :key="i" class="addr-r"><span class="k"><Skeleton class="soft" :w="28" :h="10" /></span><span class="v"><Skeleton :w="i === 1 ? 190 : 210" :h="11" /></span><Skeleton :w="14" :h="14" class="soft" /></div>
        </div>
      </div>
      <div class="svc-perm">
        <div v-for="i in 2" :key="i" class="perm">
          <Skeleton :w="30" :h="30" class="svs-ic" />
          <span class="perm-t"><span class="svs-l17"><Skeleton :w="i === 1 ? 96 : 52" :h="12" /></span><span class="svs-l16"><Skeleton class="soft" :w="i === 1 ? 250 : 230" :h="10" /></span></span>
          <Skeleton shape="pill" :w="i === 1 ? 82 : 82" :h="26" />
        </div>
      </div>
    </div>
    <div class="sv-row">
      <div class="paper" style="flex: 1.75">
        <div class="ph"><h3>仓库</h3><span class="sp" /></div>
        <table class="tbl">
          <thead><tr><th>名称</th><th class="r">大小</th><th class="r">最新版本</th><th class="hide-min">最后提交</th></tr></thead>
          <tbody>
            <tr v-for="(r, i) in REPOS" :key="i">
              <td><div class="rp-n"><Skeleton :w="28" :h="28" class="svs-ic" /><span style="min-width: 0"><span class="svs-l17"><Skeleton :w="r[0]" :h="12" /></span><span class="svs-l14"><Skeleton class="soft" :w="r[1]" :h="9" /></span></span></div></td>
              <td class="r"><Skeleton :w="44" :h="10" /></td>
              <td class="r"><Skeleton :w="36" :h="10" /></td>
              <td class="hide-min"><Skeleton :w="120" :h="10" /></td>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="paper" style="flex: 1">
        <div class="ph"><h3>最近备份</h3><span class="sp" /></div>
        <div v-for="i in 4" :key="i" class="li"><Skeleton :w="26" :h="26" class="svs-ic" /><span class="t"><span class="svs-l16"><Skeleton :w="90" :h="11" /></span><span class="svs-l16"><Skeleton class="soft" :w="`${[70, 64, 74, 80][i - 1]}%`" :h="10" /></span></span></div>
        <div class="pf"><Skeleton :w="14" :h="14" class="soft" /><Skeleton class="soft" :w="190" :h="10" /></div>
      </div>
    </div>
  </div>

  <!-- 仓库概况 -->
  <div v-else-if="kind === 'repo'" class="sv-row" style="align-items: flex-start" aria-busy="true" aria-hidden="true">
    <div class="paper" style="flex: 1.5">
      <div class="ph"><h3>仓库信息</h3></div>
      <div class="kvc">
        <div v-for="(w, i) in KV" :key="i" class="kvr"><span><Skeleton class="soft" :w="44" :h="10" /></span><span><Skeleton :w="w" :h="11" /></span><span /></div>
      </div>
    </div>
    <div class="sv-in" style="flex: 1">
      <div class="paper">
        <div class="ph"><h3>访问设置</h3></div>
        <div class="kvc">
          <div v-for="w in [70, 90, 100, 100]" :key="w" class="kvr"><span><Skeleton class="soft" :w="44" :h="10" /></span><span><Skeleton :w="w" :h="11" /></span><span /></div>
        </div>
      </div>
    </div>
  </div>

  <!-- 用户列表 -->
  <template v-else-if="kind === 'people'">
    <div v-for="i in 7" :key="i" class="pu" aria-hidden="true">
      <div class="pu-r"><Skeleton :w="26" :h="26" class="svs-av" /><span class="pu-t"><span class="svs-l16"><Skeleton :w="`${[48, 40, 36, 44, 38, 42, 46][i - 1]}%`" :h="11" /></span><span class="svs-l16"><Skeleton class="soft" :w="`${[26, 22, 20, 24, 22, 20, 24][i - 1]}%`" :h="9" /></span></span></div>
    </div>
  </template>

  <!-- 权限表格 -->
  <div v-else-if="kind === 'matrix'" class="acl-scroll" aria-busy="true" aria-hidden="true">
    <table class="mx">
      <thead>
        <tr>
          <th>路径</th>
          <th v-for="i in 4" :key="i"><div class="who-h"><Skeleton :w="52" :h="11" /><Skeleton class="soft" :w="34" :h="9" /></div></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="r in 4" :key="r">
          <td><span class="path"><Skeleton :w="14" :h="14" class="soft" /><Skeleton :w="`${[20, 90, 60, 70][r - 1]}px`" :h="11" /></span></td>
          <td v-for="c in 4" :key="c"><Skeleton shape="pill" :w="64" :h="24" class="svs-cell" /></td>
        </tr>
      </tbody>
    </table>
  </div>

  <!-- 钩子配置 -->
  <div v-else-if="kind === 'hook'" aria-busy="true" aria-hidden="true">
    <div v-for="(s, i) in [3, 2, 2, 3]" :key="i" class="hk-sec">
      <h4><span class="svs-l18"><Skeleton :w="[96, 56, 84, 120][i]" :h="12" /></span></h4>
      <p v-if="i !== 3"><span class="svs-l16"><Skeleton class="soft" :w="`${[96, 74, 66][i % 3]}%`" :h="10" /></span><span v-if="i === 0" class="svs-l16"><Skeleton class="soft" :w="88" :h="10" /></span></p>
      <div v-if="i === 0" class="rule-l"><span v-for="n in s" :key="n" class="svs-l18"><Skeleton :w="`${[82, 90, 76][n - 1]}%`" :h="10" class="soft" /></span></div>
      <div v-else-if="i === 1" class="pu-g"><Skeleton v-for="w in [74, 66, 56]" :key="w" :w="w" :h="22" class="svs-chip6" /></div>
      <Skeleton v-else-if="i === 2" :w="`100%`" :h="64" class="svs-ta" />
      <div v-else class="svs-btn"><Skeleton shape="pill" :w="132" :h="30" /></div>
    </div>
  </div>

  <!-- 钩子预览（怎么串联） -->
  <div v-else-if="kind === 'hook-chain'" class="chain" aria-busy="true" aria-hidden="true">
    <div class="ch-n entry"><Skeleton :w="26" :h="26" class="svs-ic" /><span class="t"><span class="svs-l17"><Skeleton :w="110" :h="12" /></span><span class="svs-l16"><Skeleton class="soft" :w="340" :h="10" /></span></span></div>
    <div class="ch-sub"><div class="ch-n mine"><Skeleton :w="26" :h="26" class="svs-ic" /><span class="t"><span class="svs-l17"><Skeleton :w="190" :h="12" /></span><span class="svs-l16"><Skeleton class="soft" :w="230" :h="10" /></span></span></div></div>
  </div>

  <!-- 备份列表行 -->
  <template v-else-if="kind === 'backups'">
    <tr v-for="i in 4" :key="i" aria-hidden="true">
      <td><Skeleton :w="[96, 92, 118, 118][i - 1]" :h="11" /></td>
      <td class="r"><Skeleton :w="34" :h="10" class="soft" /></td>
      <td class="r"><Skeleton :w="40" :h="10" class="soft" /></td>
      <td class="hide-min"><Skeleton :w="30" :h="10" class="soft" /></td>
      <td><Skeleton :w="52" :h="11" /></td>
      <td />
    </tr>
  </template>
</template>
