<script setup lang="ts">
import { CircleAlert, FileCode, History, Info, LoaderCircle, Lock, Plus, RefreshCw, Terminal, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { STANDARD_HOOKS, useHooksStore } from "../../../stores/hooks";
import { hookTitle, hookWhen, isHook, stateTag } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import EmptyState from "../../ui/EmptyState.vue";
import ErrorState from "../../ui/ErrorState.vue";
import Seg from "../../ui/Seg.vue";
import CodeArea from "./CodeArea.vue";
import DiffLines from "./DiffLines.vue";
import HookActions from "./HookActions.vue";
import HookTag from "./HookTag.vue";
import PaneHead from "./PaneHead.vue";
import SampleBar from "./SampleBar.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const ed = computed(() => h.ed);
const std = computed(() => STANDARD_HOOKS.find(([n]) => n === h.sel));
const form = computed(() => (isHook(h.sel) ? h.formOf(h.sel) : undefined));
const tag = computed(() => stateTag(form.value?.state ?? "none", h.sel));
const entry = computed(() => (ed.value ? h.entry(ed.value.name) : undefined));
const name = computed(() => ed.value?.name ?? h.sel);
const template = computed(() => entry.value?.kind === "template");
const readonly = computed(() => !!ed.value?.data && (!ed.value.data.editable || template.value));
const hasTemplate = computed(() => !!h.entry(`${h.sel}.tmpl`));
const origin = computed<[string, string]>(() => {
  const e = entry.value;
  if (!e) return ["neu", t("新文件")];
  if (e.opensvn) return ["pri", t("OpenSvn 写的")];
  if (e.kind === "template") return ["neu", t("SVN 示例")];
  if (e.kind === "other") return ["neu", t("辅助文件")];
  return ["warn", t("原有脚本")];
});
const when = computed(() => hookWhen(entry.value?.hook?.replace(/\.local$/, "") ?? "") || hookWhen(h.sel) || t("不会被 svn 直接执行"));
/** The script behind the commit rules of the pre-commit page. */
const isRules = computed(() => h.sel === h.rulesScript);
const inUse = computed(() => isRules.value && !h.editorDirty && !!h.formOf("pre-commit")?.config && h.slot("pre-commit").enabled);
const lineCount = computed(() => ed.value?.content.split("\n").length ?? 0);
const check = computed(() => ed.value?.check ?? null);
const errors = computed(() => check.value?.errors ?? []);
const errorLine = computed(() => errors.value.find((e) => e.line)?.line ?? null);
const raw = computed(() => errors.value.map((e) => (e.source ? `${e.message}\n    ${e.source}` : e.message)).join("\n"));
const mode = computed({ get: () => ed.value?.mode ?? "code", set: (v: "code" | "diff") => void h.showDiff(v) });
const MODES: { value: "code" | "diff"; label: string }[] = [
  { value: "code", get label() { return t("编辑"); } },
  { value: "diff", get label() { return t("差异"); } },
];
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead :title="std ? hookTitle(h.sel) : name" :code="std ? name : undefined" :file="!std">
      <template v-if="h.editorDirty"><span class="hk-dirty" :title="t('有未保存改动')" /><span class="hk-tag is-warn">{{ t("未保存") }}</span></template>
      <HookTag v-else-if="form" :tone="tag.tone" :text="tag.text" icon />
      <span v-if="readonly" class="hk-tag is-neu">{{ t("只读") }}</span>
      <template #acts><HookActions /></template>
    </PaneHead>
    <SampleBar />

    <EmptyState v-if="!ed" :title="t('尚未创建 {name}', { name: h.sel })" :desc="t('触发时机：{when}。新建的脚本直接放行，再按需要往里加检查。', { when: hookWhen(h.sel) })">
      <template #icon><FileCode class="ic" /></template>
      <Btn variant="primary" size="sm" @click="h.createHook(h.sel)"><Plus class="ic sm inv" />{{ t("创建") }}</Btn>
      <Btn v-if="hasTemplate" variant="out" size="sm" @click="h.select(`${h.sel}.tmpl`, true)"><FileCode class="ic sm" />{{ t("参考 SVN 示例") }}</Btn>
    </EmptyState>
    <div v-else-if="ed.loading" class="hk-wait"><LoaderCircle class="ic spin" />{{ t("正在读取") }}</div>
    <ErrorState v-else-if="ed.error" :title="t('没能读取 {name}', { name: ed.name })" :detail="ed.error">
      <Btn variant="primary" size="sm" @click="h.openFile(ed.name)"><RefreshCw class="ic sm inv" />{{ t("重试读取") }}</Btn>
    </ErrorState>
    <EmptyState v-else-if="ed.data?.content == null" :title="t('不能在这里编辑')" :desc="ed.data?.reason ?? ''">
      <template #icon><Lock class="ic" /></template>
    </EmptyState>
    <template v-else>
      <div class="me-strip hk-strip">
        <span :class="['hk-tag', `is-${origin[0]}`]">{{ origin[1] }}</span>
        <span :class="['hk-grow', { ell: !inUse }]">{{ inUse ? t("正在使用的提交拦截脚本，改动后点「应用改动」生效") : when }}</span>
        <Btn v-if="h.editorDirty" variant="ghost" size="xs" @click="h.discard()">{{ t("放弃改动") }}</Btn>
        <span class="hk-num hk-lines">{{ t("{n} 行", { n: lineCount }) }}</span>
        <Seg v-if="!readonly" v-model="mode" :options="MODES" />
        <Btn v-if="ed.data.exists" variant="out" size="xs" :title="t('备份与回滚')" :aria-label="t('备份与回滚')" @click="h.dlg = { kind: 'backups' }"><History class="ic sm" /><span class="hide-min">{{ t("回滚") }}</span></Btn>
      </div>
      <template v-if="ed.mode === 'diff' && !readonly">
        <div v-if="!ed.preview" class="hk-wait"><LoaderCircle class="ic spin" />{{ t("正在比较") }}</div>
        <DiffLines v-else :diff="ed.preview.diff" />
      </template>
      <CodeArea v-else :key="ed.name" :model-value="ed.content" :readonly="readonly" :error-lines="errors.flatMap((e) => (e.line ? [e.line] : []))" :jump="ed.jump" :label="t('{name} 脚本内容', { name: ed.name })" @update:model-value="h.setContent" @save="h.save()" />

      <div class="hk-console" role="status">
        <div v-if="readonly" class="hk-row hk-wrap"><Lock class="ic" /><b>{{ t("只读文件") }}</b><span>{{ template ? t("这是 SVN 提供的 .tmpl 示例文件，不能直接修改保存。") : ed.data.reason }}</span></div>
        <div v-else-if="!check" class="hk-row"><Terminal class="ic" /><span class="muted">{{ t("正在检查语法") }}</span></div>
        <div v-else-if="!check.checkable" class="hk-row hk-wrap"><Info class="ic" /><b>{{ t("未进行语法检查") }}</b><span>{{ t("{reason}。仍可查看差异并保存，保存前会自动备份。", { reason: check.reason ?? t("服务器上没有对应的检查工具") }) }}</span></div>
        <template v-else-if="!check.ok">
          <div class="hk-row hk-wrap">
            <CircleAlert class="ic hk-red" /><b>{{ t("语法预检未通过") }}</b><span v-if="errorLine" class="tag sm conf">{{ t("第 {line} 行出错", { line: errorLine }) }}</span>
            <span class="hk-grow" />
            <Btn v-if="errorLine" variant="out" size="xs" @click="h.jumpTo(errorLine)">{{ t("跳到第 {line} 行", { line: errorLine }) }}</Btn>
            <Btn variant="out" size="xs" @click="h.runCheck()"><RefreshCw class="ic sm" />{{ t("重新检查") }}</Btn>
            <Btn v-if="ed.data.exists" variant="out" size="xs" @click="h.dlg = { kind: 'backups' }">{{ t("回滚到上一版") }}</Btn>
          </div>
          <pre class="selectable">{{ raw }}</pre>
        </template>
        <div v-else class="hk-row hk-wrap"><Terminal class="ic" /><b>{{ t("语法预检通过") }}</b><span class="muted">{{ t("保存前会在 hooks 同目录自动备份") }}</span></div>
        <div v-for="w in check?.warnings ?? []" :key="w" class="hk-row hk-w"><TriangleAlert class="ic" /><span>{{ w }}</span></div>
      </div>
    </template>
  </div>
</template>
