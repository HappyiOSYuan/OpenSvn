<script setup lang="ts">
import { T } from "../../../i18n/T";
import { Ban, Check, ChevronRight, CircleAlert, FileCode, FileText, Info, Play, Plus, TriangleAlert, X } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import type { HookRulesConfig } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import { testTicket } from "../../../utils/ticket";
import Btn from "../../ui/Btn.vue";
import ErrLine from "../ErrLine.vue";
import MergeGuard from "./MergeGuard.vue";
import PaneHead from "./PaneHead.vue";
import SampleBar from "./SampleBar.vue";
import Toggle from "./Toggle.vue";
import { listText, t } from "../../../i18n";

const h = useHooksStore();
const sv = useServerStore();
const slot = computed(() => h.slot("pre-commit"));
const off = computed(() => slot.value.exists && !slot.value.enabled);
const form = computed(() => h.rulesForm);
const rules = computed(() => h.rules);
const open = ref<string>("merge");
const flip = (id: string) => (open.value = open.value === id ? "" : id);
const canApply = computed(() => !!form.value && (h.rulesDirty || (!!rules.value && !rules.value.installed && h.anyRule(form.value))));

/** The server has what the form shows: the button says so instead of looking like work left to do. */
const applied = computed(() => !!rules.value?.installed && !rules.value.disabled && !off.value && !h.rulesDirty);
const applyTitle = computed(() => {
  if (applied.value) return t("表单里的内容已经应用到服务器");
  return form.value && !rules.value?.installed && !h.anyRule(form.value) ? t("先开启一条规则") : "";
});

type Key = keyof HookRulesConfig;
const RULES = computed<{ id: Key; title: string; desc: string }[]>(() => [
  { id: "require_message", title: t("必须写提交说明"), desc: t("提交说明少于设定字数时拦截，避免空白或无意义提交记录") },
  { id: "ticket", title: t("提交说明必须带单号"), desc: t("按设定格式检查需求单或缺陷编号") },
  { id: "max_file_size", title: t("限制单个文件大小"), desc: t("防止误提交安装包、录屏或大型构建产物") },
  { id: "forbidden_extensions", title: t("禁止某些文件类型"), desc: t("按扩展名拦截不需要进入版本库的文件") },
]);
const MB = 1024 * 1024;
const mb = computed({
  get: () => Math.round(((form.value?.max_file_size.max_bytes ?? 0) / MB) * 100) / 100,
  set: (v: number) => {
    if (form.value) form.value.max_file_size.max_bytes = Math.max(0, Math.round((Number(v) || 0) * MB));
  },
});
/** The example follows the language until the user types their own. */
const typed = ref<string | null>(null);
const sample = computed({ get: () => typed.value ?? t("PROJ-123 修正结算金额的舍入方式"), set: (v: string) => (typed.value = v) });
const trial = computed(() => (form.value ? testTicket(form.value.ticket.format, form.value.ticket.regex, sample.value) : "bad"));
const ext = ref("");
const adding = ref(false);
function addExt() {
  const e = ext.value.trim().replace(/^\*?\./, "").toLowerCase();
  const list = form.value?.forbidden_extensions.extensions;
  if (e && list && !list.includes(e)) list.push(e);
  ext.value = "";
  adding.value = false;
}
function removeExt(e: string) {
  if (form.value) form.value.forbidden_extensions.extensions = form.value.forbidden_extensions.extensions.filter((x) => x !== e);
}

const merge = computed(() => sv.hook);
const mergeTag = computed<[string, string]>(() => {
  if (!merge.value) return ["neu", t("读取中")];
  if (sv.hookSelf && !sv.hookSelf.ok) return ["conf", t("自检没通过")];
  if (!merge.value.installed) return ["neu", t("未安装")];
  if (merge.value.non_ascii_unprotected) return ["conf", t("需要更新")];
  if (merge.value.permission_issues.length) return ["mod", t("权限需修复")];
  return ["ok", t("已安装")];
});
watch(
  () => merge.value?.non_ascii_unprotected || merge.value?.outdated,
  (v) => v && (open.value = "merge"),
  { immediate: true },
);
const onCount = computed(() => (rules.value?.installed && rules.value.config ? RULES.value.filter((r) => rules.value!.config![r.id].enabled).length : 0));
const local = computed(() => (h.files?.files ?? []).find((f) => f.kind === "original" && f.hook === "pre-commit.local" && f.exists));
const installedAny = computed(() => !!(rules.value?.installed || merge.value?.installed));
const toggleMerge = () => (sv.dlg = { kind: merge.value?.installed ? "hookUninstall" : "hookInstall" });
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead>
      <h3>pre-commit</h3>
      <span v-if="!slot.exists" class="tag sm neu">{{ t("未创建") }}</span>
      <span v-else :class="['tag sm', off ? 'mod' : 'ok']">{{ off ? t("已停用") : t("已启用") }}</span>
      <template #acts>
        <Btn v-if="slot.exists" :variant="off ? 'primary' : 'red-soft'" size="sm" :loading="h.busy === 'toggle'" @click="h.toggle('pre-commit')"><component :is="off ? Play : Ban" class="ic sm" />{{ off ? t("重新启用") : t("停用") }}</Btn>
        <Btn v-if="slot.exists" variant="out" size="sm" :title="t('打开 pre-commit 入口脚本')" @click="h.select('pre-commit', true)"><FileCode class="ic sm" /><span class="hide-min">{{ t("入口脚本") }}</span></Btn>
        <Btn v-if="!h.converted" variant="primary" size="sm" :disabled="!canApply" :title="applyTitle" :loading="h.busy === 'rules'" @click="h.saveRules()"><Check class="ic sm inv" />{{ applied ? t("已应用") : t("应用改动") }}</Btn>
      </template>
    </PaneHead>
    <SampleBar />
    <div v-if="off" class="me-strip hk-warn"><TriangleAlert class="ic" /><span><b>{{ t("pre-commit 已停用：") }}</b>{{ t("现在所有提交都会直接放行，不会执行下面的检查与原有脚本。随时可以重新启用。") }}</span></div>
    <div v-else class="me-strip"><Info class="ic" /><span>{{ installedAny ? t("提交写入前依次执行：管理员合并检查、提交拦截模板（已开 {n} 条），通过后执行原有脚本。", { n: onCount }) : t("开启下面的检查后，服务器会在提交写入前拦截不合要求的提交。") }}</span></div>

    <div class="hk-body">
      <ErrLine v-if="h.rulesError" :text="h.rulesError" />
      <div v-if="rules?.existing_sample" class="note info"><Info class="ic" /><span>{{ t("现在的 pre-commit 是原样的 SVN 示例。应用规则后只备份它，不再运行。") }}</span></div>
      <div v-if="rules?.disabled" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("提交拦截规则没有在运行") }}</b>{{ t("pre-commit 处于停用状态。点「重新启用」恢复。") }}</span></div>
      <div v-if="rules?.permission_issues.length" class="note warn"><CircleAlert class="ic" /><span><b>{{ t("运行 svnserve 的账号可能用不了这些文件") }}</b><T k="{files}。重新保存一次规则会改回 755 / 644。"><template #files><span class="mono">{{ listText(rules.permission_issues) }}</span></template></T></span><Btn variant="out" size="sm" @click="h.saveRules(false, rules.config ?? undefined)">{{ t("重新保存") }}</Btn></div>
      <div v-if="h.converted" class="note warn hk-conv">
        <FileCode class="ic" />
        <span><b>{{ t("提交拦截模板已转为直接编辑脚本") }}</b><T k="{script} 由你手动维护，下面前 4 条模板表单已停用（管理员合并检查与原有脚本不受影响）。恢复时会先备份你改过的脚本。"><template #script><span class="mono">{{ h.rulesScript }}</span></template></T></span>
        <span class="hk-note-a">
          <Btn variant="out" size="sm" @click="h.select(h.rulesScript, true)">{{ t("打开脚本编辑") }}</Btn>
          <Btn variant="out" size="sm" :loading="h.busy === 'rules'" @click="h.restoreTemplates()">{{ t("恢复为模板管理") }}</Btn>
        </span>
      </div>
      <div v-else-if="rules?.modified.length" class="note warn"><TriangleAlert class="ic" /><span><b>{{ t("脚本被手动改过") }}</b><T k="{files}。保存规则会覆盖它们，覆盖前会先备份。"><template #files><span class="mono">{{ listText(rules.modified) }}</span></template></T></span></div>

      <template v-if="form">
        <section v-for="r in RULES" :key="r.id" :class="['hk-card', { active: open === r.id && !h.converted, locked: h.converted }]" :data-rule="r.id">
          <div class="hk-card-h" role="button" tabindex="0" :aria-expanded="open === r.id && !h.converted" @click="h.converted ? h.select(h.rulesScript, true) : flip(r.id)" @keydown.enter.self.prevent="h.converted ? h.select(h.rulesScript, true) : flip(r.id)" @keydown.space.self.prevent="h.converted ? h.select(h.rulesScript, true) : flip(r.id)">
            <ChevronRight :class="['hk-tw', { open: open === r.id && !h.converted }]" />
            <span class="hk-card-t"><b>{{ r.title }}</b><span>{{ h.converted ? t("已由 {script} 手动接管，点击打开脚本", { script: h.rulesScript }) : r.desc }}</span></span>
            <span v-if="h.converted" class="tag sm neu">{{ t("手动脚本") }}</span>
            <Toggle v-else :on="form[r.id].enabled" :label="r.title" @toggle="(form[r.id].enabled = !form[r.id].enabled), form[r.id].enabled && (open = r.id)" />
          </div>
          <div v-if="open === r.id && !h.converted" class="hk-card-b">
            <label v-if="r.id === 'require_message'" class="hk-row">{{ t("最少提交说明字数") }}<input v-model.number="form.require_message.min_chars" type="number" min="1" max="1000" class="input mono hk-n" />{{ t("字（不含首尾空白）") }}</label>
            <template v-else-if="r.id === 'ticket'">
              <label class="hk-f">{{ t("单号格式") }}<input v-model="form.ticket.format" class="input mono" spellcheck="false" /></label>
              <div class="hk-row">
                <label class="hk-row"><input v-model="form.ticket.regex" type="checkbox" />{{ t("按正则表达式") }}</label>
                <span v-if="!form.ticket.regex" class="muted"><T k="{num} 是数字，{key} 是大写字母"><template #num><span class="mono">{n}</span></template><template #key><span class="mono">{KEY}</span></template></T></span>
              </div>
              <div class="hk-f">
                <span>{{ t("用一条提交说明试一试") }}</span>
                <span class="hk-row">
                  <input v-model="sample" class="input hk-grow" :aria-label="t('试测用的提交说明')" />
                  <span :class="['tag sm', trial === 'bad' ? 'mod' : trial === 'ok' ? 'ok' : 'conf']">{{ trial === "bad" ? t("格式有误") : trial === "ok" ? t("匹配通过") : t("会被拒绝") }}</span>
                </span>
              </div>
            </template>
            <label v-else-if="r.id === 'max_file_size'" class="hk-row">{{ t("单个文件上限") }}<input v-model.number="mb" type="number" min="0" step="1" class="input mono hk-n" />MB</label>
            <div v-else class="hk-f">
              <span>{{ t("禁止提交的文件扩展名") }}</span>
              <span class="pu-g">
                <span v-for="e in form.forbidden_extensions.extensions" :key="e" class="gchip">{{ e }}<button type="button" class="x hk-x" :aria-label="t('移除 {name}', { name: e })" :title="t('移除')" @click="removeExt(e)"><X /></button></span>
                <input v-if="adding" v-model="ext" v-focus class="input mono hk-add" placeholder=".dmg" :aria-label="t('扩展名')" @keydown.enter.prevent="addExt" @keydown.esc.stop="adding = false" @blur="addExt" />
                <button v-else type="button" class="gchip add" @click="adding = true"><Plus />{{ t("添加扩展名") }}</button>
              </span>
            </div>
            <label class="hk-f">{{ t("拒绝时向提交人显示的文字") }}<textarea v-model="form[r.id].message" class="ta2" :aria-label="t('{title}的拒绝文字', { title: r.title })" /></label>
            <div class="hk-row hk-between">
              <span class="muted"><T k="生成到 {script}"><template #script><span class="mono">{{ h.rulesScript }}</span></template></T></span>
              <Btn variant="out" size="xs" :disabled="!h.anyRule(form)" :title="h.anyRule(form) ? '' : t('先开启一条规则')" @click="h.dlg = { kind: 'convert' }"><FileCode class="ic sm" />{{ t("转为直接编辑脚本") }}</Btn>
            </div>
          </div>
        </section>
      </template>

      <section :class="['hk-card', { active: open === 'merge' }]" data-rule="merge">
        <div class="hk-card-h" role="button" tabindex="0" :aria-expanded="open === 'merge'" @click="flip('merge')" @keydown.enter.self.prevent="flip('merge')" @keydown.space.self.prevent="flip('merge')">
          <ChevronRight :class="['hk-tw', { open: open === 'merge' }]" />
          <span class="hk-card-t"><b>{{ t("只允许管理员合并") }}</b><span>{{ t("pre-commit 钩子，在服务器上检查每一次提交") }}</span></span>
          <span :class="['tag sm', mergeTag[0]]">{{ mergeTag[1] }}</span>
          <Toggle :on="!!merge?.installed" :disabled="!merge" :label="t('只允许管理员合并')" @toggle="toggleMerge" />
        </div>
        <div v-show="open === 'merge'" class="hk-card-b"><MergeGuard /></div>
      </section>

      <section v-if="local" class="hk-card">
        <div class="hk-card-h" role="button" tabindex="0" @click="h.select(local.name, true)" @keydown.enter.self.prevent="h.select(local.name, true)">
          <FileText class="hk-tw" />
          <span class="hk-card-t"><b class="mono">{{ local.name }}</b><span>{{ t("原有的脚本，改名保留，在上面的检查通过后执行") }}</span></span>
          <span class="tag sm mod">{{ t("原有脚本") }}</span>
        </div>
      </section>
    </div>
  </div>
</template>

<script lang="ts">
export default { directives: { focus: { mounted: (el: HTMLElement) => el.focus({ preventScroll: true }) } } };
</script>
