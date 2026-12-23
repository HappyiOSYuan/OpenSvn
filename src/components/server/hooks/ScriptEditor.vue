<script setup lang="ts">
import { Check, CircleAlert, FileCode, History, Info, LoaderCircle, Lock, Plus, RefreshCw, Terminal, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { STANDARD_HOOKS, useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";
import EmptyState from "../../ui/EmptyState.vue";
import ErrorState from "../../ui/ErrorState.vue";
import Seg from "../../ui/Seg.vue";
import CodeArea from "./CodeArea.vue";
import DiffLines from "./DiffLines.vue";
import PaneHead from "./PaneHead.vue";
import Toggle from "./Toggle.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const ed = computed(() => h.ed);
const std = computed(() => STANDARD_HOOKS.find(([n]) => n === h.sel));
const slot = computed(() => (std.value ? h.slot(h.sel) : null));
const entry = computed(() => (ed.value ? h.entry(ed.value.name) : undefined));
const name = computed(() => ed.value?.name ?? h.sel);
const template = computed(() => entry.value?.kind === "template");
const readonly = computed(() => !!ed.value?.data && (!ed.value.data.editable || template.value));
/** `pre-commit.tmpl` -> `pre-commit`, when that hook does not exist yet. */
const createFor = computed(() => {
  const hook = template.value ? name.value.replace(/\.tmpl$/, "") : "";
  return STANDARD_HOOKS.some(([n]) => n === hook) && !h.slot(hook).exists ? hook : "";
});
const hasTemplate = computed(() => !!h.entry(`${h.sel}.tmpl`));
const origin = computed<[string, string]>(() => {
  const e = entry.value;
  if (!e) return ["neu", t("新文件")];
  if (e.opensvn) return ["pri", t("OpenSvn 写的")];
  if (e.kind === "template") return ["neu", t("SVN 示例")];
  if (e.kind === "other") return ["neu", t("辅助文件")];
  return ["mod", t("原有脚本")];
});
const when = computed(() => STANDARD_HOOKS.find(([n]) => n === entry.value?.hook?.replace(/\.local$/, ""))?.[1] ?? std.value?.[1] ?? t("不会被 svn 直接执行"));
/** The script behind the commit rules of the pre-commit page. */
const isRules = computed(() => h.sel === h.rulesScript);
const inUse = computed(() => isRules.value && !h.editorDirty && !!h.rules?.installed && !h.rules.disabled && h.slot("pre-commit").enabled);
const lineCount = computed(() => ed.value?.content.split("\n").length ?? 0);
const check = computed(() => ed.value?.check ?? null);
const errors = computed(() => check.value?.errors ?? []);
const errorLine = computed(() => errors.value.find((e) => e.line)?.line ?? null);
const raw = computed(() => errors.value.map((e) => (e.source ? `${e.message}\n    ${e.source}` : e.message)).join("\n"));
const canSave = computed(() => h.editorDirty && (!check.value || check.value.ok));
const mode = computed({ get: () => ed.value?.mode ?? "code", set: (v: "code" | "diff") => void h.showDiff(v) });
const MODES: { value: "code" | "diff"; label: string }[] = [
  { value: "code", get label() { return t("编辑"); } },
  { value: "diff", get label() { return t("差异"); } },
];
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead>
      <h3 :title="name">{{ name }}</h3>
      <template v-if="ed">
        <span v-if="h.editorDirty" class="hk-dirty" :title="t('有未保存改动')" /><span v-if="h.editorDirty" class="tag sm mod hide-min">{{ t("未保存") }}</span>
        <span v-if="readonly" class="tag sm neu">{{ t("只读") }}</span>
      </template>
      <span v-else class="tag sm neu">{{ t("未创建") }}</span>
      <template #acts>
        <Toggle v-if="slot?.exists" :on="slot.enabled" :label="slot.enabled ? t('停用此钩子') : t('启用此钩子')" @toggle="h.toggle(h.sel)" />
        <Btn v-if="isRules || h.sel === 'pre-commit' || h.sel === 'post-commit'" variant="out" size="sm" @click="h.select(isRules ? 'pre-commit' : h.sel)">{{ t("返回设置") }}</Btn>
        <template v-if="ed?.data?.content != null">
          <Seg v-if="!readonly" v-model="mode" :options="MODES" />
          <Btn v-if="ed.data.exists" variant="out" size="sm" :title="t('备份与回滚')" :aria-label="t('备份与回滚')" @click="h.dlg = { kind: 'backups' }"><History class="ic sm" /><span class="hide-min">{{ t("回滚") }}</span></Btn>
          <Btn v-if="!readonly" variant="primary" size="sm" :disabled="!canSave" :loading="h.busy === 'save'" @click="h.save()"><Check class="ic sm inv" />{{ t("保存") }}</Btn>
        </template>
      </template>
    </PaneHead>

    <EmptyState v-if="!ed" :title="t('尚未创建 {name}', { name: h.sel })" :desc="t('触发时机：{when}。可以基于 SVN 自带的 {name}.tmpl 示例创建，或新建空白脚本。', { when: std?.[1] ?? '', name: h.sel })">
      <template #icon><FileCode class="ic" /></template>
      <Btn v-if="hasTemplate" variant="primary" size="sm" @click="h.createFrom(h.sel, true)"><Plus class="ic sm inv" />{{ t("从 {name}.tmpl 创建", { name: h.sel }) }}</Btn>
      <Btn variant="out" size="sm" @click="h.createFrom(h.sel, false)">{{ t("新建空白脚本") }}</Btn>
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
        <span :class="['tag sm', origin[0]]">{{ origin[1] }}</span>
        <span :class="['hk-grow', { ell: !inUse }]">{{ inUse ? t("正在使用的提交拦截脚本，改动后点「保存」生效") : when }}</span>
        <Btn v-if="createFor" variant="primary" size="xs" @click="h.createFrom(createFor, true)"><Plus class="ic sm inv" />{{ t("以此创建 {name}", { name: createFor }) }}</Btn>
        <Btn v-if="h.editorDirty" variant="ghost" size="xs" @click="h.discard()">{{ t("放弃改动") }}</Btn>
        <span class="hk-num">{{ t("{n} 行", { n: lineCount }) }}</span>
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
