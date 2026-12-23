<script lang="ts">
import { ref } from "vue";
/** Kept while the rule editor replaces the list. */
const query = ref("");
export default { directives: { focus: { mounted: (el: HTMLElement) => el.focus({ preventScroll: true }) } } };
</script>

<script setup lang="ts">
import { T } from "../../../i18n/T";
import { ChevronRight, FileCode, Folder, ListChecks, Lock, Pencil, Plus, Search, Trash2, X } from "lucide-vue-next";
import { computed, watch } from "vue";
import type { HookDirRule, HookRulesConfig, PreCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import { names, offHours, periodsText } from "../../../utils/hookForm";
import { testTicket } from "../../../utils/ticket";
import Btn from "../../ui/Btn.vue";
import Banner from "./Banner.vue";
import MergeGuard from "./MergeGuard.vue";
import Toggle from "./Toggle.vue";
import { listText, t } from "../../../i18n";
import { newRule } from "./rules";

const h = useHooksStore();
const sv = useServerStore();
const cfg = computed(() => h.drafts["pre-commit"] as PreCommitCfg);
const rules = computed(() => cfg.value.rules);
watch(() => sv.curRepo, () => (query.value = ""));

// ---- directory rules ----
const found = computed(() => {
  const q = query.value.trim().toLowerCase();
  return cfg.value.dirs.filter((r) => !q || [r.name, r.path, ...r.allowed, ...r.exceptions].some((x) => x.toLowerCase().includes(q)));
});
function addRule() {
  const rule = newRule({ periods: offHours() });
  cfg.value.dirs.push(rule);
  h.rule = rule.id;
}
const removeRule = (r: HookDirRule) => (cfg.value.dirs = cfg.value.dirs.filter((x) => x.id !== r.id));
const whoLine = (r: HookDirRule) => t("允许：{who}（例外：{except}）", { who: names(r.allowed), except: r.exceptions.length ? listText(r.exceptions) : t("无") });

// ---- the checks of the whole repository ----
type Key = keyof HookRulesConfig;
const open = ref<string>("");
const flip = (id: string) => (open.value = open.value === id ? "" : id);
const MB = 1024 * 1024;
const mb = computed({
  get: () => Math.round((rules.value.max_file_size.max_bytes / MB) * 100) / 100,
  set: (v: number) => (rules.value.max_file_size.max_bytes = Math.max(0, Math.round((Number(v) || 0) * MB))),
});
const SPECS = computed<{ id: Key; title: string; desc: string }[]>(() => [
  { id: "require_message", title: t("必须写提交说明"), desc: t("少于 {n} 个字时拦截", { n: rules.value.require_message.min_chars }) },
  { id: "ticket", title: t("提交说明必须带单号"), desc: t("要求匹配格式 {format}", { format: rules.value.ticket.format }) },
  { id: "max_file_size", title: t("限制单个文件大小"), desc: t("超过 {n} MB 时拦截", { n: mb.value }) },
  {
    id: "forbidden_extensions",
    title: t("禁止某些文件类型"),
    desc: rules.value.forbidden_extensions.extensions.length ? t("拦截 {list}", { list: listText(rules.value.forbidden_extensions.extensions.map((e) => `.${e}`)) }) : t("按扩展名拦截不需要进入版本库的文件"),
  },
]);
function toggleSpec(id: Key) {
  rules.value[id].enabled = !rules.value[id].enabled;
  if (rules.value[id].enabled) open.value = id;
}
const anyRule = computed(() => SPECS.value.some((s) => rules.value[s.id].enabled));
/** The example follows the language until the user types their own. */
const typed = ref<string | null>(null);
const sample = computed({ get: () => typed.value ?? t("PROJ-123 修正结算金额的舍入方式"), set: (v: string) => (typed.value = v) });
const trial = computed(() => testTicket(rules.value.ticket.format, rules.value.ticket.regex, sample.value));
const ext = ref("");
const adding = ref(false);
function addExt() {
  const e = ext.value.trim().replace(/^\*?\./, "").toLowerCase();
  const list = rules.value.forbidden_extensions.extensions;
  if (e && !list.includes(e)) list.push(e);
  ext.value = "";
  adding.value = false;
}
const removeExt = (e: string) => (rules.value.forbidden_extensions.extensions = rules.value.forbidden_extensions.extensions.filter((x) => x !== e));

// ---- only admins may merge ----
const merge = computed(() => sv.hook);
/** Installed, also while pre-commit is switched off: the lists are still there. */
const present = computed(() => !!(merge.value?.installed || merge.value?.disabled));
const mergeTag = computed<[string, string] | null>(() => {
  if (!merge.value) return ["neu", t("读取中")];
  if (sv.hookSelf && !sv.hookSelf.ok) return ["err", t("自检没通过")];
  if (merge.value.disabled) return ["neu", t("已停用")];
  if (!merge.value.installed) return null;
  if (merge.value.non_ascii_unprotected || merge.value.outdated) return ["err", t("需要更新")];
  if (merge.value.permission_issues.length) return ["warn", t("权限需修复")];
  return null;
});
const mergeDesc = computed(() => {
  const c = present.value ? merge.value?.config : null;
  return c ? t("合并进 {dirs} 时仅允许 {admins}", { dirs: listText(c.protected), admins: names(c.admins) }) : t("在服务器上检查每一次提交，合并进受保护目录要管理员来做");
});
watch(
  () => merge.value?.non_ascii_unprotected || merge.value?.outdated,
  (v) => v && (open.value = "merge"),
  { immediate: true },
);
const toggleMerge = () => (sv.dlg = { kind: present.value ? "hookUninstall" : "hookInstall" });

const locked = computed(() => [t("按目录限制提交人员与时间"), ...SPECS.value.map((s) => s.title), t("只允许管理员合并")]);
const script = computed(() => h.formOf("pre-commit")?.modified[0] ?? h.rulesScript);
</script>

<template>
  <template v-if="h.converted">
    <Banner tone="warn" :icon="FileCode" :title="t('脚本被手工改过，当前无法按表单解析')">
      <T k="服务器上的 {script} 含有手动修改的逻辑，表单已锁定，以免覆盖你的脚本。可以继续在脚本编辑器里维护，或恢复为表单管理（恢复前会自动备份你改过的脚本）。"><template #script><span class="mono">{{ script }}</span></template></T>
      <template #acts>
        <Btn variant="primary" size="sm" @click="h.select(h.entry(script) ? script : 'pre-commit', true)"><FileCode class="ic sm inv" />{{ t("编辑脚本") }}</Btn>
        <Btn variant="out" size="sm" :loading="h.busy === 'form'" @click="h.restoreForm('pre-commit')">{{ t("恢复为表单管理") }}</Btn>
      </template>
    </Banner>
    <section class="hk-blk">
      <div class="hk-blk-h">
        <span class="hk-blk-t"><Lock class="ic sm" />{{ t("以下表单已暂停（只读）") }}</span>
        <span class="hk-tag is-warn">{{ t("由手工脚本接管") }}</span>
      </div>
      <div v-for="(title, i) in locked" :key="title" class="hk-spec is-locked">
        <div class="hk-spec-h">
          <FileCode class="ic sm" />
          <span class="hk-spec-t"><b>{{ title }}</b><span>{{ i ? t("已由手工脚本接管") : t("已由手工脚本接管，表单无法读取具体规则") }}</span></span>
          <span class="hk-tag is-warn">{{ t("手工脚本") }}</span>
        </div>
      </div>
    </section>
  </template>

  <template v-else>
    <section class="hk-blk" data-block="dirs">
      <div class="hk-blk-h">
        <span class="hk-blk-t"><Folder class="ic sm" />{{ t("按目录限制谁、什么时间能提交") }}<span class="hk-tag is-pri">{{ t("{n} 条", { n: cfg.dirs.length }) }}</span></span>
        <Btn variant="primary" size="xs" @click="addRule"><Plus class="ic sm inv" />{{ t("新增目录规则") }}</Btn>
      </div>
      <div v-if="cfg.dirs.length" class="hk-dr-tools">
        <label class="search-box">
          <Search class="ic" />
          <input v-model="query" class="input" type="text" spellcheck="false" :placeholder="t('搜索目录路径、规则名或成员')" :aria-label="t('搜索目录规则')" />
          <button v-if="query" type="button" class="hk-clear" :aria-label="t('清空搜索')" @click="query = ''"><X /></button>
        </label>
        <span class="hk-muted">{{ t("共显示 {n} 条，按服务器时间判断", { n: found.length }) }}</span>
      </div>
      <p v-if="!cfg.dirs.length" class="hk-blank">{{ t("还没有目录规则。新增一条，限定某个目录在什么时间只有谁能提交。") }}</p>
      <div v-else-if="!found.length" class="hk-pick-empty">
        <span>{{ t("没有匹配「{query}」的目录规则", { query }) }}</span>
        <Btn variant="out" size="xs" @click="query = ''">{{ t("清空搜索") }}</Btn>
      </div>
      <div v-for="r in found" :key="r.id" class="hk-dr" :data-dir="r.id">
        <div class="hk-dr-n">
          <div><span class="hk-ell">{{ r.name || t("未命名规则") }}</span><span v-if="!r.enabled" class="hk-tag is-neu">{{ t("已停用") }}</span></div>
          <div class="hk-dr-p" :title="r.path">{{ r.path }}{{ r.recursive ? t("（含子目录）") : "" }}</div>
        </div>
        <div class="hk-dr-m">
          <span class="hk-ell" :title="whoLine(r)">{{ whoLine(r) }}</span>
          <span class="hk-ell hk-muted" :title="periodsText(r.periods)">{{ periodsText(r.periods) }}</span>
        </div>
        <div class="hk-dr-a">
          <Toggle :on="r.enabled" :label="t('启停 {name}', { name: r.name })" @toggle="r.enabled = !r.enabled" />
          <Btn variant="out" size="xs" :aria-label="t('编辑 {name}', { name: r.name })" @click="h.rule = r.id"><Pencil class="ic sm" />{{ t("编辑") }}</Btn>
          <Btn class="red-t" variant="ghost" size="xs" icon :aria-label="t('删除 {name}', { name: r.name })" :title="t('删除')" @click="removeRule(r)"><Trash2 class="ic sm" /></Btn>
        </div>
      </div>
    </section>

    <section class="hk-blk">
      <div class="hk-blk-h">
        <span class="hk-blk-t"><ListChecks class="ic sm" />{{ t("通用提交规范（作用于整个仓库）") }}</span>
        <span class="hk-muted">{{ t("点击任意一条展开设置") }}</span>
      </div>
      <div v-for="s in SPECS" :key="s.id" class="hk-spec" :data-rule="s.id">
        <div class="hk-spec-h" :class="{ open: open === s.id }" role="button" tabindex="0" :aria-expanded="open === s.id" @click="flip(s.id)" @keydown.enter.self.prevent="flip(s.id)" @keydown.space.self.prevent="flip(s.id)">
          <ChevronRight :class="['hk-tw', { open: open === s.id }]" />
          <span class="hk-spec-t"><b>{{ s.title }}</b><span>{{ s.desc }}</span></span>
          <Toggle :on="rules[s.id].enabled" :label="s.title" @toggle="toggleSpec(s.id)" />
        </div>
        <div v-if="open === s.id" class="hk-spec-b">
          <label v-if="s.id === 'require_message'" class="hk-row">{{ t("最少提交说明字数") }}<input v-model.number="rules.require_message.min_chars" type="number" min="1" max="1000" class="input mono hk-n" />{{ t("字（不含首尾空白）") }}</label>
          <template v-else-if="s.id === 'ticket'">
            <label class="hk-field">{{ t("单号格式") }}<input v-model="rules.ticket.format" class="input mono" spellcheck="false" /></label>
            <div class="hk-row">
              <label class="hk-row"><input v-model="rules.ticket.regex" type="checkbox" />{{ t("按正则表达式") }}</label>
              <span v-if="!rules.ticket.regex" class="hk-muted"><T k="{num} 是数字，{key} 是大写字母"><template #num><span class="mono">{n}</span></template><template #key><span class="mono">{KEY}</span></template></T></span>
            </div>
            <div class="hk-field">
              <span>{{ t("用一条提交说明试一试") }}</span>
              <span class="hk-row">
                <input v-model="sample" class="input hk-grow" :aria-label="t('试测用的提交说明')" />
                <span :class="['hk-tag', trial === 'bad' ? 'is-warn' : trial === 'ok' ? 'is-ok' : 'is-err']">{{ trial === "bad" ? t("格式有误") : trial === "ok" ? t("匹配通过") : t("会被拒绝") }}</span>
              </span>
            </div>
          </template>
          <label v-else-if="s.id === 'max_file_size'" class="hk-row">{{ t("单个文件上限") }}<input v-model.number="mb" type="number" min="0" step="1" class="input mono hk-n" />MB</label>
          <div v-else class="hk-field">
            <span>{{ t("禁止提交的文件扩展名") }}</span>
            <span class="hk-chips">
              <span v-for="e in rules.forbidden_extensions.extensions" :key="e" class="hk-who"><span class="hk-who-n">{{ e }}</span><button type="button" :aria-label="t('移除 {name}', { name: e })" :title="t('移除')" @click="removeExt(e)"><X /></button></span>
              <input v-if="adding" v-model="ext" v-focus class="input mono hk-add" placeholder=".dmg" :aria-label="t('扩展名')" @keydown.enter.prevent="addExt" @keydown.esc.stop="adding = false" @blur="addExt" />
              <button v-else type="button" class="hk-who is-add" @click="adding = true"><Plus />{{ t("添加扩展名") }}</button>
            </span>
          </div>
          <label class="hk-field">{{ t("拒绝时向提交人显示的文字") }}<textarea v-model="rules[s.id].message" class="ta2" :aria-label="t('{title}的拒绝文字', { title: s.title })" /></label>
          <div class="hk-row hk-between">
            <span class="hk-muted"><T k="生成到 {script}"><template #script><span class="mono">{{ h.rulesScript }}</span></template></T></span>
            <Btn variant="out" size="xs" :disabled="!anyRule" :title="anyRule ? '' : t('先开启一条规则')" @click="h.dlg = { kind: 'convert' }"><FileCode class="ic sm" />{{ t("转为直接编辑脚本") }}</Btn>
          </div>
        </div>
      </div>
      <div class="hk-spec" data-rule="merge">
        <div class="hk-spec-h" :class="{ open: open === 'merge' }" role="button" tabindex="0" :aria-expanded="open === 'merge'" @click="flip('merge')" @keydown.enter.self.prevent="flip('merge')" @keydown.space.self.prevent="flip('merge')">
          <ChevronRight :class="['hk-tw', { open: open === 'merge' }]" />
          <span class="hk-spec-t"><b>{{ t("只允许管理员合并") }}</b><span>{{ mergeDesc }}</span></span>
          <span v-if="mergeTag" :class="['hk-tag', `is-${mergeTag[0]}`]">{{ mergeTag[1] }}</span>
          <Toggle :on="present" :disabled="!merge" :label="t('只允许管理员合并')" @toggle="toggleMerge" />
        </div>
        <div v-show="open === 'merge'" class="hk-spec-b"><MergeGuard /></div>
      </div>
    </section>
  </template>
</template>
