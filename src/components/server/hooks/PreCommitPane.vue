<script setup lang="ts">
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
import Toggle from "./Toggle.vue";

const h = useHooksStore();
const sv = useServerStore();
const slot = computed(() => h.slot("pre-commit"));
const off = computed(() => slot.value.exists && !slot.value.enabled);
const form = computed(() => h.rulesForm);
const rules = computed(() => h.rules);
const open = ref<string>("merge");
const flip = (id: string) => (open.value = open.value === id ? "" : id);
const canApply = computed(() => !h.converted && !!form.value && (h.rulesDirty || (!!rules.value && !rules.value.installed && h.anyRule(form.value))));

type Key = keyof HookRulesConfig;
const RULES: { id: Key; title: string; desc: string }[] = [
  { id: "require_message", title: "必须写提交说明", desc: "提交说明少于设定字数时拦截，避免空白或无意义提交记录" },
  { id: "ticket", title: "提交说明必须带单号", desc: "按设定格式检查需求单或缺陷编号" },
  { id: "max_file_size", title: "限制单个文件大小", desc: "防止误提交安装包、录屏或大型构建产物" },
  { id: "forbidden_extensions", title: "禁止某些文件类型", desc: "按扩展名拦截不需要进入版本库的文件" },
];
const MB = 1024 * 1024;
const mb = computed({
  get: () => Math.round(((form.value?.max_file_size.max_bytes ?? 0) / MB) * 100) / 100,
  set: (v: number) => {
    if (form.value) form.value.max_file_size.max_bytes = Math.max(0, Math.round((Number(v) || 0) * MB));
  },
});
const sample = ref("PROJ-123 修正结算金额的舍入方式");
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
  if (!merge.value) return ["neu", "读取中"];
  if (sv.hookSelf && !sv.hookSelf.ok) return ["conf", "自检没通过"];
  if (!merge.value.installed) return ["neu", "未安装"];
  if (merge.value.non_ascii_unprotected) return ["conf", "需要更新"];
  if (merge.value.permission_issues.length) return ["mod", "权限需修复"];
  return ["ok", "已安装"];
});
watch(
  () => merge.value?.non_ascii_unprotected || merge.value?.outdated,
  (v) => v && (open.value = "merge"),
  { immediate: true },
);
const onCount = computed(() => (rules.value?.installed && rules.value.config ? RULES.filter((r) => rules.value!.config![r.id].enabled).length : 0));
const local = computed(() => (h.files?.files ?? []).find((f) => f.kind === "original" && f.hook === "pre-commit.local" && f.exists));
const installedAny = computed(() => !!(rules.value?.installed || merge.value?.installed));
const toggleMerge = () => (sv.dlg = { kind: merge.value?.installed ? "hookUninstall" : "hookInstall" });
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead>
      <h3>pre-commit</h3>
      <span v-if="!slot.exists" class="tag sm neu">未创建</span>
      <span v-else :class="['tag sm', off ? 'mod' : 'ok']">{{ off ? "已停用" : "已启用" }}</span>
      <template #acts>
        <Btn v-if="slot.exists" :variant="off ? 'primary' : 'red-soft'" size="sm" :loading="h.busy === 'toggle'" @click="h.toggle('pre-commit')"><component :is="off ? Play : Ban" class="ic sm" />{{ off ? "重新启用" : "停用" }}</Btn>
        <Btn v-if="slot.exists" variant="out" size="sm" title="打开 pre-commit 入口脚本" @click="h.select('pre-commit', true)"><FileCode class="ic sm" /><span class="hide-min">入口脚本</span></Btn>
        <Btn variant="primary" size="sm" :disabled="!canApply" :loading="h.busy === 'rules'" @click="h.saveRules()"><Check class="ic sm inv" />应用改动</Btn>
      </template>
    </PaneHead>
    <div v-if="off" class="me-strip hk-warn"><TriangleAlert class="ic" /><span><b>pre-commit 已停用：</b>现在所有提交都会直接放行，不会执行下面的检查与原有脚本。随时可以重新启用。</span></div>
    <div v-else class="me-strip"><Info class="ic" /><span>{{ installedAny ? `提交写入前依次执行：管理员合并检查、提交拦截模板（已开 ${onCount} 条），通过后执行原有脚本。` : "开启下面的检查后，服务器会在提交写入前拦截不合要求的提交。" }}</span></div>

    <div class="hk-body">
      <ErrLine v-if="h.rulesError" :text="h.rulesError" />
      <div v-if="rules?.disabled" class="note warn"><TriangleAlert class="ic" /><span><b>提交拦截规则没有在运行</b>pre-commit 处于停用状态。点「重新启用」恢复。</span></div>
      <div v-if="rules?.permission_issues.length" class="note warn"><CircleAlert class="ic" /><span><b>运行 svnserve 的账号可能用不了这些文件</b><span class="mono">{{ rules.permission_issues.join("、") }}</span>。重新保存一次规则会改回 755 / 644。</span><Btn variant="out" size="sm" @click="h.saveRules(false, rules.config ?? undefined)">重新保存</Btn></div>
      <div v-if="h.converted" class="note warn hk-conv">
        <FileCode class="ic" />
        <span><b>提交拦截模板已转为直接编辑脚本</b><span class="mono">{{ h.rulesScript }}</span> 由你手动维护，下面前 4 条模板表单已停用（管理员合并检查与原有脚本不受影响）。恢复时会先备份你改过的脚本。</span>
        <span class="hk-note-a">
          <Btn variant="out" size="sm" @click="h.select(h.rulesScript, true)">打开脚本编辑</Btn>
          <Btn variant="out" size="sm" :loading="h.busy === 'rules'" @click="h.restoreTemplates()">恢复为模板管理</Btn>
        </span>
      </div>
      <div v-else-if="rules?.modified.length" class="note warn"><TriangleAlert class="ic" /><span><b>脚本被手动改过</b><span class="mono">{{ rules.modified.join("、") }}</span>。保存规则会覆盖它们，覆盖前会先备份。</span></div>

      <template v-if="form">
        <section v-for="r in RULES" :key="r.id" :class="['hk-card', { active: open === r.id && !h.converted, locked: h.converted }]" :data-rule="r.id">
          <div class="hk-card-h" role="button" tabindex="0" :aria-expanded="open === r.id && !h.converted" @click="h.converted ? h.select(h.rulesScript, true) : flip(r.id)" @keydown.enter.self.prevent="h.converted ? h.select(h.rulesScript, true) : flip(r.id)" @keydown.space.self.prevent="h.converted ? h.select(h.rulesScript, true) : flip(r.id)">
            <ChevronRight :class="['hk-tw', { open: open === r.id && !h.converted }]" />
            <span class="hk-card-t"><b>{{ r.title }}</b><span>{{ h.converted ? `已由 ${h.rulesScript} 手动接管，点击打开脚本` : r.desc }}</span></span>
            <span v-if="h.converted" class="tag sm neu">手动脚本</span>
            <Toggle v-else :on="form[r.id].enabled" :label="r.title" @toggle="(form[r.id].enabled = !form[r.id].enabled), form[r.id].enabled && (open = r.id)" />
          </div>
          <div v-if="open === r.id && !h.converted" class="hk-card-b">
            <label v-if="r.id === 'require_message'" class="hk-row">最少提交说明字数<input v-model.number="form.require_message.min_chars" type="number" min="1" max="1000" class="input mono hk-n" />字（不含首尾空白）</label>
            <template v-else-if="r.id === 'ticket'">
              <label class="hk-f">单号格式<input v-model="form.ticket.format" class="input mono" spellcheck="false" /></label>
              <div class="hk-row">
                <label class="hk-row"><input v-model="form.ticket.regex" type="checkbox" />按正则表达式</label>
                <span v-if="!form.ticket.regex" class="muted"><span class="mono">{n}</span> 是数字，<span class="mono">{KEY}</span> 是大写字母</span>
              </div>
              <div class="hk-f">
                <span>用一条提交说明试一试</span>
                <span class="hk-row">
                  <input v-model="sample" class="input hk-grow" aria-label="试测用的提交说明" />
                  <span :class="['tag sm', trial === 'bad' ? 'mod' : trial === 'ok' ? 'ok' : 'conf']">{{ trial === "bad" ? "格式有误" : trial === "ok" ? "匹配通过" : "会被拒绝" }}</span>
                </span>
              </div>
            </template>
            <label v-else-if="r.id === 'max_file_size'" class="hk-row">单个文件上限<input v-model.number="mb" type="number" min="0" step="1" class="input mono hk-n" />MB</label>
            <div v-else class="hk-f">
              <span>禁止提交的文件扩展名</span>
              <span class="pu-g">
                <span v-for="e in form.forbidden_extensions.extensions" :key="e" class="gchip">{{ e }}<button type="button" class="x hk-x" :aria-label="`移除 ${e}`" title="移除" @click="removeExt(e)"><X /></button></span>
                <input v-if="adding" v-model="ext" v-focus class="input mono hk-add" placeholder=".dmg" aria-label="扩展名" @keydown.enter.prevent="addExt" @keydown.esc.stop="adding = false" @blur="addExt" />
                <button v-else type="button" class="gchip add" @click="adding = true"><Plus />添加扩展名</button>
              </span>
            </div>
            <label class="hk-f">拒绝时向提交人显示的文字<textarea v-model="form[r.id].message" class="ta2" :aria-label="`${r.title}的拒绝文字`" /></label>
            <div class="hk-row hk-between">
              <span class="muted">生成到 <span class="mono">{{ h.rulesScript }}</span></span>
              <Btn variant="out" size="xs" :disabled="!h.anyRule(form)" :title="h.anyRule(form) ? '' : '先开启一条规则'" @click="h.dlg = { kind: 'convert' }"><FileCode class="ic sm" />转为直接编辑脚本</Btn>
            </div>
          </div>
        </section>
      </template>

      <section :class="['hk-card', { active: open === 'merge' }]" data-rule="merge">
        <div class="hk-card-h" role="button" tabindex="0" :aria-expanded="open === 'merge'" @click="flip('merge')" @keydown.enter.self.prevent="flip('merge')" @keydown.space.self.prevent="flip('merge')">
          <ChevronRight :class="['hk-tw', { open: open === 'merge' }]" />
          <span class="hk-card-t"><b>只允许管理员合并</b><span>pre-commit 钩子，在服务器上检查每一次提交</span></span>
          <span :class="['tag sm', mergeTag[0]]">{{ mergeTag[1] }}</span>
          <Toggle :on="!!merge?.installed" :disabled="!merge" label="只允许管理员合并" @toggle="toggleMerge" />
        </div>
        <div v-show="open === 'merge'" class="hk-card-b"><MergeGuard /></div>
      </section>

      <section v-if="local" class="hk-card">
        <div class="hk-card-h" role="button" tabindex="0" @click="h.select(local.name, true)" @keydown.enter.self.prevent="h.select(local.name, true)">
          <FileText class="hk-tw" />
          <span class="hk-card-t"><b class="mono">{{ local.name }}</b><span>原有的脚本，改名保留，在上面的检查通过后执行</span></span>
          <span class="tag sm mod">原有脚本</span>
        </div>
      </section>
    </div>
  </div>
</template>

<script lang="ts">
export default { directives: { focus: { mounted: (el: HTMLElement) => el.focus({ preventScroll: true }) } } };
</script>
