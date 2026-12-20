<script setup lang="ts">
import { Check, CircleAlert, CircleCheck, CircleDot, Eye, FileText, Plus, RefreshCw, ShieldCheck, ShieldHalf, Webhook, Wrench, X } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useServerStore } from "../../stores/server";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import SvSkeleton from "./SvSkeleton.vue";
import PopMenu, { type PopItem } from "./PopMenu.vue";

const sv = useServerStore();
const pv = ref("chain");
const cfg = computed(() => sv.hookCfg);
const installed = computed(() => !!sv.hook?.installed);
const failed = computed(() => !!sv.hookSelf && !sv.hookSelf.ok);
const win = computed(() => sv.hook?.platform === "windows");
const ext = computed(() => (win.value ? ".bat" : ""));
const files = computed(() => sv.hookPv?.files ?? []);
const tabs = computed(() => [{ value: "chain", label: "怎么串联" }, ...files.value.map((f) => ({ value: f.name, label: f.name.replace(/^opensvn-/, "") }))]);
const code = computed(() => files.value.find((f) => f.name === pv.value)?.content.split("\n") ?? []);
watch(files, (f) => {
  if (pv.value !== "chain" && !f.some((x) => x.name === pv.value)) pv.value = "chain";
});

// 配置改动后刷新预览
let t = 0;
watch(
  () => [cfg.value.admins.join(), cfg.value.protected.join(), cfg.value.message],
  () => {
    window.clearTimeout(t);
    t = window.setTimeout(() => void sv.loadHookPreview(), 350);
  },
);
const adminItems = computed<PopItem[]>(() => (sv.users?.users ?? []).filter((x) => !cfg.value.admins.includes(x.name)).map((x) => ({ key: x.name, label: x.name })));
const newPath = ref("");
const adding = ref(false);
function addPath() {
  let p = newPath.value.trim();
  if (!p) return (adding.value = false);
  if (!p.startsWith("/")) p = `/${p}`;
  if (!cfg.value.protected.includes(p)) cfg.value.protected.push(p);
  newPath.value = "";
  adding.value = false;
}
const hl = (l: string) => (/^\s*(#|rem\b)/.test(l) ? "cm" : "");
const caseIcon = (ok: boolean) => (ok ? CircleCheck : CircleAlert);
const perms = computed(() => sv.hook?.permission_issues ?? []);
const existing = computed(() => sv.hook?.existing_pre_commit ?? sv.hookPv?.existing_pre_commit ?? sv.hook?.chained_original ?? null);
</script>

<template>
  <div class="paper hk-form">
    <div class="hk-st">
      <span class="li-ic pri" style="width: 34px; height: 34px; border-radius: 10px"><ShieldHalf /></span>
      <span class="t"><b>只允许管理员合并</b><span>pre-commit 钩子，在服务器上检查每一次提交</span></span>
      <Skeleton v-if="!sv.hook" :w="58" :h="22" class="svs-chip6" />
      <span v-else-if="installed && !failed" class="tag ok"><Check class="ic" />已安装</span>
      <span v-else-if="failed" class="tag conf"><CircleAlert class="ic" />自检没通过</span>
      <span v-else class="tag neu">未安装</span>
    </div>
    <div v-if="!sv.hook" class="hk-scroll" style="flex: 1; overflow: auto; padding: 4px 16px 90px"><SvSkeleton kind="hook" /></div>
    <div v-else class="hk-scroll" style="flex: 1; overflow: auto; padding: 4px 16px 90px">
      <div v-if="sv.hookSelf" class="hk-sec">
        <h4>自检<span class="muted" style="font-weight: 400; font-size: 12px">{{ sv.hookSelf.method === "svnmucc" ? "用 svnmucc 的测试事务" : "只检查文件（没有 svnmucc）" }}</span></h4>
        <div class="chk3">
          <div v-for="(c, i) in sv.hookSelf.cases" :key="i" :class="['c3', c.ok ? 'ok' : 'bad']">
            <span class="ci"><component :is="caseIcon(c.ok)" /></span>
            <span class="t">{{ c.name }}<small v-if="c.detail">{{ c.detail }}</small></span>
            <span v-if="c.ok && c.actual" :class="['tag sm', c.expected === 'reject' ? 'conf' : 'ok']">{{ c.expected === "reject" ? "会拒绝" : "会放行" }}</span>
          </div>
        </div>
        <div v-if="sv.hookSelf.notes.length" class="sv-raw" style="margin-top: 8px">{{ sv.hookSelf.notes.join("\n") }}</div>
        <div v-if="failed" class="note red" style="margin-top: 8px"><CircleAlert class="ic" /><span><b style="display: block">现在所有提交都会被拒绝</b>钩子没有按预期工作。{{ perms.length ? "下面的文件权限不对，可以直接修正。" : "可以先卸载，恢复原来的 pre-commit。" }}</span></div>
        <p v-else style="margin: 8px 0 0; font-size: 11.5px; color: var(--ink-3)">测试事务都由合并检查自己拒绝，只报告「会拒绝 / 会放行」，不会产生新版本。</p>
      </div>
      <div v-if="installed && perms.length" class="hk-sec">
        <div class="note warn" style="align-items: center">
          <CircleAlert class="ic" />
          <span style="flex: 1"><b style="display: block">运行 svnserve 的账号可能用不了这些文件</b><span class="mono">{{ perms.join("、") }}</span>（配置文件别人读不到，或脚本没有执行位）。修正后脚本是 755，配置文件是 644，配置文件里没有密码。</span>
          <Btn variant="out" size="sm" :loading="sv.hookBusy === 'install'" @click="sv.fixHookPermissions()"><Wrench class="ic sm" />修复权限</Btn>
        </div>
      </div>
      <div v-if="!installed" class="hk-sec">
        <h4>什么时候用</h4>
        <p>普通账号对 /trunk 根目录有写权限时，权限规则拦不住合并。这时用钩子在服务器上检查每次提交。能收紧目录权限的话，用「用户与权限」里的 <button type="button" class="sv-lnk" @click="sv.tab = 'acl'">保护分支</button> 更简单。</p>
        <div class="rule-l">
          <div class="rule-i"><Check class="ic" /><span>改动了任何路径上的 <span class="mono">svn:mergeinfo</span>，包括只合并到子目录的挑版本合并</span></div>
          <div class="rule-i"><Check class="ic" /><span>从其他分支复制进受保护目录的路径（<span class="mono">svnlook changed --copy-info</span>）</span></div>
          <div class="rule-i"><Check class="ic" /><span>命中时看提交人在不在管理员名单里，不在就拒绝，并显示下面的说明</span></div>
        </div>
      </div>
      <div class="hk-sec">
        <h4>管理员</h4>
        <p>名单存在服务器上（hooks 目录里的配置文件），不放在客户端。</p>
        <div class="pu-g">
          <span v-for="a in cfg.admins" :key="a" class="gchip">{{ a }}<span class="x" role="button" title="移除" @click="cfg.admins = cfg.admins.filter((x) => x !== a)"><X /></span></span>
          <PopMenu v-if="adminItems.length" :items="adminItems" :width="200" @pick="(k) => cfg.admins.push(k)">
            <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />添加</button></template>
          </PopMenu>
        </div>
      </div>
      <div class="hk-sec">
        <h4>受保护的目标</h4>
        <p>合并进这些目录的提交要管理员来做。</p>
        <div class="pu-g">
          <span v-for="p in cfg.protected" :key="p" class="gchip">{{ p }}<span class="x" role="button" title="移除" @click="cfg.protected = cfg.protected.filter((x) => x !== p)"><X /></span></span>
          <input v-if="adding" v-model="newPath" class="input mono" style="width: 150px; height: 24px; border-radius: 6px" placeholder="/trunk" data-autofocus @keydown.enter.prevent="addPath" @keydown.esc.stop="adding = false" @blur="addPath" />
          <button v-else type="button" class="gchip add" @click="adding = true"><Plus />添加目录</button>
        </div>
      </div>
      <div class="hk-sec">
        <h4>拒绝时显示的说明</h4>
        <p>会原样出现在对方的提交失败对话框里。</p>
        <textarea v-model="cfg.message" class="ta2" />
      </div>
      <div class="hk-sec" style="display: flex; gap: 8px; align-items: center">
        <template v-if="!installed"><Btn variant="primary" :disabled="!cfg.admins.length || !cfg.protected.length" @click="sv.dlg = { kind: 'hookInstall' }"><ShieldCheck class="ic sm inv" />安装钩子…</Btn></template>
        <template v-else>
          <Btn variant="out" :loading="sv.hookBusy === 'install'" @click="sv.saveHookConfig()"><Check class="ic sm" />保存配置</Btn>
          <Btn variant="out" :loading="sv.hookBusy === 'selftest'" @click="sv.selftest()"><RefreshCw class="ic sm" />重新自检</Btn>
          <span style="flex: 1" />
          <Btn variant="ghost" class="red-t" @click="sv.dlg = { kind: 'hookUninstall' }">卸载</Btn>
        </template>
      </div>
    </div>
  </div>

  <div class="paper" style="flex: 1; min-width: 0">
    <div class="ph"><Seg v-model="pv" :options="tabs" /><span class="sp" /><span class="ro-b"><Eye />只读预览</span></div>
    <div v-if="!sv.hook" class="sv-scroll" style="padding: 0 0 90px"><SvSkeleton kind="hook-chain" /></div>
    <div v-else-if="pv === 'chain'" class="sv-scroll" style="padding: 0 0 90px">
      <div :key="pv" class="chain ch-in">
        <div class="ch-n entry"><span class="li-ic"><Webhook /></span><span class="t"><b>pre-commit{{ ext }}</b><span>svn 每次提交前调用的入口。安装后只负责按顺序调用下面{{ existing ? "两个" : "的检查" }}</span></span><span class="tag neu">改写</span></div>
        <div class="ch-sub">
          <div class="ch-n mine"><span class="li-ic"><ShieldHalf /></span><span class="t"><b>opensvn-merge-guard{{ win ? ".ps1" : ".sh" }}</b><span>只允许管理员合并，先运行</span></span><span class="tag pri">新增</span></div>
          <div v-if="existing" class="ch-n"><span class="li-ic"><FileText /></span><span class="t"><b>pre-commit.local{{ ext }}</b><span>你们原来的 pre-commit，改名后原样保留</span></span><span class="tag neu">保留</span></div>
        </div>
      </div>
      <div style="padding: 0 16px">
        <div class="note info ch-note"><CircleDot class="ic" /><span>任何一个拒绝，提交就被拒绝。{{ existing ? `安装前把原来的文件备份为 pre-commit${ext}.bak-<日期>；` : "" }}卸载时恢复成安装前的样子。合并检查放在前面，是为了让自检的测试事务在它这里就被拦下，不会走到原来的脚本。</span></div>
      </div>
    </div>
    <div v-else class="code-v">
      <div v-for="(l, i) in code" :key="i" class="el"><span class="g">{{ i + 1 }}</span><span :class="['c', hl(l)]">{{ l || " " }}</span></div>
    </div>
  </div>
</template>
