<script setup lang="ts">
import { T } from "../../../i18n/T";
import { Check, CircleAlert, CircleCheck, Plus, RefreshCw, ShieldCheck, TriangleAlert, Wrench, X } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import * as api from "../../../api/server";
import { useHooksStore } from "../../../stores/hooks";
import { plain, useServerStore } from "../../../stores/server";
import Btn from "../../ui/Btn.vue";
import PopMenu, { type PopItem } from "../PopMenu.vue";
import SvSkeleton from "../SvSkeleton.vue";
import { listText, t } from "../../../i18n";

/** The merge check: state, settings, install, self test, permission repair, uninstall. */
const sv = useServerStore();
const h = useHooksStore();
const cfg = computed(() => sv.hookCfg);
/** pre-commit is switched off. Writing the check now (`hook_install`) would switch it on again. */
const off = computed(() => !!sv.hook?.disabled);
const installed = computed(() => !!(sv.hook?.installed || sv.hook?.disabled));
const failed = computed(() => !!sv.hookSelf && !sv.hookSelf.ok);
const win = computed(() => sv.hook?.platform === "windows");
const perms = computed(() => sv.hook?.permission_issues ?? []);
/** An unchanged SVN sample is only backed up, never run behind the check. */
const sample = computed(() => !!(sv.hook?.existing_sample ?? sv.hookPv?.existing_sample));
const existing = computed(() => (sample.value ? null : sv.hook?.existing_pre_commit ?? sv.hookPv?.existing_pre_commit ?? sv.hook?.chained_original ?? null));
const script = computed(() => `opensvn-merge-guard${win.value ? ".ps1" : ".sh"}`);

// The install dialog lists the files of the preview.
let timer = 0;
watch(
  () => [cfg.value.admins.join(), cfg.value.protected.join(), cfg.value.message],
  () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void sv.loadHookPreview(), 350);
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
const caseIcon = (ok: boolean) => (ok ? CircleCheck : CircleAlert);

/** Only the script is replaced: the settings stay what the server has, not what is being edited here. */
const updating = ref(false);
async function update() {
  const config = sv.hook?.config;
  if (!config || !sv.curRepo) return;
  updating.value = true;
  try {
    sv.hook = await api.hookInstall(sv.nodeId, sv.curRepo, plain(config));
    await sv.selftest();
  } catch (e) {
    sv.failPod("srv-hook", () => t("没能更新脚本"), e);
  } finally {
    updating.value = false;
  }
}
</script>

<template>
  <SvSkeleton v-if="!sv.hook" kind="hook" />
  <template v-else>
    <div v-if="sv.hook.disabled" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("合并检查没有在运行") }}</b>{{ t("pre-commit 处于停用状态，现在合并不会被拦。") }}{{ t("要改名单或脚本，先启用 pre-commit。") }}</span></div>
    <div v-if="sv.hook.non_ascii_unprotected" class="note red"><CircleAlert class="ic" /><span><b>{{ t("受保护目录含中文，旧脚本拦不住，请更新") }}</b>{{ t("现在合并进这些目录的提交会直接放行。") }}</span><Btn variant="red" size="sm" :loading="updating" :disabled="off" @click="update">{{ t("更新脚本") }}</Btn></div>
    <div v-else-if="sv.hook.outdated" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("合并检查脚本有新版本") }}</b>{{ t("设置不变，只换脚本。") }}</span><Btn variant="out" size="sm" :loading="updating" :disabled="off" @click="update">{{ t("一键更新") }}</Btn></div>
    <div v-if="sv.hook.modified" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("脚本被手动改过") }}</b><T k="{script}。保存配置会覆盖它。"><template #script><span class="mono">{{ script }}</span></template></T></span></div>

    <div v-if="sv.hookSelf" class="hk-sec">
      <h4>{{ t("自检") }}<span class="muted hk-thin">{{ sv.hookSelf.method === "svnmucc" ? t("用 svnmucc 的测试事务") : t("只检查文件（没有 svnmucc）") }}</span></h4>
      <div class="chk3">
        <div v-for="(c, i) in sv.hookSelf.cases" :key="i" :class="['c3', c.ok ? 'ok' : 'bad']">
          <span class="ci"><component :is="caseIcon(c.ok)" /></span>
          <span class="t">{{ c.name }}<small v-if="c.detail">{{ c.detail }}</small></span>
          <span v-if="c.ok && c.actual" :class="['tag sm', c.expected === 'reject' ? 'conf' : 'ok']">{{ c.expected === "reject" ? t("会拒绝") : t("会放行") }}</span>
        </div>
      </div>
      <div v-if="sv.hookSelf.notes.length" class="sv-raw hk-gap">{{ sv.hookSelf.notes.join("\n") }}</div>
      <div v-if="failed" class="note red hk-gap"><CircleAlert class="ic" /><span><b>{{ t("现在所有提交都会被拒绝") }}</b>{{ t("钩子没有按预期工作。") }}{{ perms.length ? t("下面的文件权限不对，可以直接修正。") : t("可以先卸载，恢复原来的 pre-commit。") }}</span></div>
      <p v-else class="hk-fine">{{ t("测试事务都由合并检查自己拒绝，只报告「会拒绝 / 会放行」，不会产生新版本。") }}</p>
    </div>
    <div v-if="installed && perms.length" class="note warn">
      <CircleAlert class="ic" />
      <span><b>{{ t("运行 svnserve 的账号可能用不了这些文件") }}</b><T k="{files}（配置文件别人读不到，或脚本没有执行位）。修正后脚本是 755，配置文件是 644，配置文件里没有密码。"><template #files><span class="mono">{{ listText(perms) }}</span></template></T></span>
      <Btn variant="out" size="sm" :loading="sv.hookBusy === 'install'" @click="sv.fixHookPermissions()"><Wrench class="ic sm" />{{ t("修复权限") }}</Btn>
    </div>
    <div v-if="!installed" class="hk-sec">
      <h4>{{ t("什么时候用") }}</h4>
      <p>{{ t("普通账号对 /trunk 根目录有写权限时，权限规则拦不住合并。这时用钩子在服务器上检查每次提交。能收紧目录权限的话，用「用户与权限」里的") }} <button type="button" class="sv-lnk" @click="sv.tab = 'acl'">{{ t("保护分支") }}</button> {{ t("更简单。") }}</p>
      <div class="rule-l">
        <div class="rule-i"><Check class="ic" /><span><T k="改动了任何路径上的 {prop}，包括只合并到子目录的挑版本合并"><template #prop><span class="mono">svn:mergeinfo</span></template></T></span></div>
        <div class="rule-i"><Check class="ic" /><span><T k="从其他分支复制进受保护目录的路径（{cmd}）"><template #cmd><span class="mono">svnlook changed --copy-info</span></template></T></span></div>
        <div class="rule-i"><Check class="ic" /><span>{{ t("命中时看提交人在不在管理员名单里，不在就拒绝，并显示下面的说明") }}</span></div>
      </div>
    </div>
    <div class="hk-sec">
      <h4>{{ t("管理员") }}</h4>
      <p>{{ t("名单存在服务器上（hooks 目录里的配置文件），不放在客户端。") }}</p>
      <div class="pu-g">
        <span v-for="a in cfg.admins" :key="a" class="gchip">{{ a }}<button type="button" class="x hk-x" :aria-label="t('移除 {name}', { name: a })" :title="t('移除')" @click="cfg.admins = cfg.admins.filter((x) => x !== a)"><X /></button></span>
        <PopMenu v-if="adminItems.length" :items="adminItems" :width="200" @pick="(k) => cfg.admins.push(k)">
          <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />{{ t("添加") }}</button></template>
        </PopMenu>
      </div>
    </div>
    <div class="hk-sec">
      <h4>{{ t("受保护的目标") }}</h4>
      <p>{{ t("合并进这些目录的提交要管理员来做。") }}</p>
      <div class="pu-g">
        <span v-for="p in cfg.protected" :key="p" class="gchip">{{ p }}<button type="button" class="x hk-x" :aria-label="t('移除 {name}', { name: p })" :title="t('移除')" @click="cfg.protected = cfg.protected.filter((x) => x !== p)"><X /></button></span>
        <input v-if="adding" v-model="newPath" class="input mono hk-add" placeholder="/trunk" @keydown.enter.prevent="addPath" @keydown.esc.stop="adding = false" @blur="addPath" />
        <button v-else type="button" class="gchip add" @click="adding = true"><Plus />{{ t("添加目录") }}</button>
      </div>
    </div>
    <div class="hk-sec">
      <h4>{{ t("拒绝时显示的说明") }}</h4>
      <p>{{ t("会原样出现在对方的提交失败对话框里。") }}</p>
      <textarea v-model="cfg.message" class="ta2" :aria-label="t('合并检查的拒绝说明')" />
    </div>
    <div class="hk-sec">
      <h4>{{ t("怎么串联") }}</h4>
      <p><T :k="'{entry} 改成入口，先运行 {script}{then}。任何一个拒绝，提交就被拒绝。卸载时恢复成安装前的样子。合并检查放在前面，是为了让自检的测试事务在它这里就被拦下。'" :params="{ entry: win ? 'pre-commit.bat' : 'pre-commit', then: existing ? t('，再运行原来的脚本（改名为 pre-commit.local 原样保留）') : '' }"><template #script><span class="mono">{{ script }}</span></template></T></p>
      <p v-if="sample">{{ t("现在的 pre-commit 是原样的 SVN 示例：只备份，不再运行。") }}</p>
    </div>
    <div class="hk-row hk-wrap">
      <Btn v-if="!installed" variant="primary" size="sm" :disabled="!cfg.admins.length || !cfg.protected.length" @click="sv.dlg = { kind: 'hookInstall' }"><ShieldCheck class="ic sm inv" />{{ t("安装钩子…") }}</Btn>
      <template v-else>
        <Btn variant="out" size="sm" :loading="sv.hookBusy === 'install'" :disabled="off" @click="sv.saveHookConfig()"><Check class="ic sm" />{{ t("保存配置") }}</Btn>
        <Btn variant="out" size="sm" :loading="sv.hookBusy === 'selftest'" :disabled="off" @click="sv.selftest()"><RefreshCw class="ic sm" />{{ t("重新自检") }}</Btn>
        <Btn variant="out" size="sm" @click="h.select(script, true)">{{ t("查看脚本") }}</Btn>
        <span class="hk-grow" />
        <Btn variant="ghost" size="sm" class="red-t" @click="sv.dlg = { kind: 'hookUninstall' }">{{ t("卸载") }}</Btn>
      </template>
    </div>
  </template>
</template>
