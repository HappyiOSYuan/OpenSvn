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
  if (!e) return ["neu", "新文件"];
  if (e.opensvn) return ["pri", "OpenSvn 写的"];
  if (e.kind === "template") return ["neu", "SVN 示例"];
  if (e.kind === "other") return ["neu", "辅助文件"];
  return ["mod", "原有脚本"];
});
const when = computed(() => STANDARD_HOOKS.find(([n]) => n === entry.value?.hook?.replace(/\.local$/, ""))?.[1] ?? std.value?.[1] ?? "不会被 svn 直接执行");
const lineCount = computed(() => ed.value?.content.split("\n").length ?? 0);
const check = computed(() => ed.value?.check ?? null);
const errors = computed(() => check.value?.errors ?? []);
const errorLine = computed(() => errors.value.find((e) => e.line)?.line ?? null);
const raw = computed(() => errors.value.map((e) => (e.source ? `${e.message}\n    ${e.source}` : e.message)).join("\n"));
const canSave = computed(() => h.editorDirty && (!check.value || check.value.ok));
const mode = computed({ get: () => ed.value?.mode ?? "code", set: (v: "code" | "diff") => void h.showDiff(v) });
const MODES: { value: "code" | "diff"; label: string }[] = [
  { value: "code", label: "编辑" },
  { value: "diff", label: "差异" },
];
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead>
      <h3 :title="name">{{ name }}</h3>
      <template v-if="ed">
        <span v-if="h.editorDirty" class="hk-dirty" title="有未保存改动" /><span v-if="h.editorDirty" class="tag sm mod hide-min">未保存</span>
        <span v-if="readonly" class="tag sm neu">只读</span>
      </template>
      <span v-else class="tag sm neu">未创建</span>
      <template #acts>
        <Toggle v-if="slot?.exists" :on="slot.enabled" :label="slot.enabled ? '停用此钩子' : '启用此钩子'" @toggle="h.toggle(h.sel)" />
        <Btn v-if="h.sel === 'pre-commit' || h.sel === 'post-commit'" variant="out" size="sm" @click="h.select(h.sel)">返回设置</Btn>
        <template v-if="ed?.data?.content != null">
          <Seg v-if="!readonly" v-model="mode" :options="MODES" />
          <Btn v-if="ed.data.exists" variant="out" size="sm" title="备份与回滚" aria-label="备份与回滚" @click="h.dlg = { kind: 'backups' }"><History class="ic sm" /><span class="hide-min">回滚</span></Btn>
          <Btn v-if="!readonly" variant="primary" size="sm" :disabled="!canSave" :loading="h.busy === 'save'" @click="h.save()"><Check class="ic sm inv" />保存</Btn>
        </template>
      </template>
    </PaneHead>

    <EmptyState v-if="!ed" :title="`尚未创建 ${h.sel}`" :desc="`触发时机：${std?.[1] ?? ''}。可以基于 SVN 自带的 ${h.sel}.tmpl 示例创建，或新建空白脚本。`">
      <template #icon><FileCode class="ic" /></template>
      <Btn v-if="hasTemplate" variant="primary" size="sm" @click="h.createFrom(h.sel, true)"><Plus class="ic sm inv" />从 {{ h.sel }}.tmpl 创建</Btn>
      <Btn variant="out" size="sm" @click="h.createFrom(h.sel, false)">新建空白脚本</Btn>
    </EmptyState>
    <div v-else-if="ed.loading" class="hk-wait"><LoaderCircle class="ic spin" />正在读取</div>
    <ErrorState v-else-if="ed.error" :title="`没能读取 ${ed.name}`" :detail="ed.error">
      <Btn variant="primary" size="sm" @click="h.openFile(ed.name)"><RefreshCw class="ic sm inv" />重试读取</Btn>
    </ErrorState>
    <EmptyState v-else-if="ed.data?.content == null" title="不能在这里编辑" :desc="ed.data?.reason ?? ''">
      <template #icon><Lock class="ic" /></template>
    </EmptyState>
    <template v-else>
      <div class="me-strip hk-strip">
        <span :class="['tag sm', origin[0]]">{{ origin[1] }}</span>
        <span class="hk-grow ell">{{ when }}</span>
        <Btn v-if="createFor" variant="primary" size="xs" @click="h.createFrom(createFor, true)"><Plus class="ic sm inv" />以此创建 {{ createFor }}</Btn>
        <Btn v-if="h.editorDirty" variant="ghost" size="xs" @click="h.discard()">放弃改动</Btn>
        <span class="hk-num">{{ lineCount }} 行</span>
      </div>
      <template v-if="ed.mode === 'diff' && !readonly">
        <div v-if="!ed.preview" class="hk-wait"><LoaderCircle class="ic spin" />正在比较</div>
        <DiffLines v-else :diff="ed.preview.diff" />
      </template>
      <CodeArea v-else :key="ed.name" :model-value="ed.content" :readonly="readonly" :error-lines="errors.flatMap((e) => (e.line ? [e.line] : []))" :jump="ed.jump" :label="`${ed.name} 脚本内容`" @update:model-value="h.setContent" @save="h.save()" />

      <div class="hk-console" role="status">
        <div v-if="readonly" class="hk-row hk-wrap"><Lock class="ic" /><b>只读文件</b><span>{{ template ? "这是 SVN 提供的 .tmpl 示例文件，不能直接修改保存。" : ed.data.reason }}</span></div>
        <div v-else-if="!check" class="hk-row"><Terminal class="ic" /><span class="muted">正在检查语法</span></div>
        <div v-else-if="!check.checkable" class="hk-row hk-wrap"><Info class="ic" /><b>未进行语法检查</b><span>{{ check.reason ?? "服务器上没有对应的检查工具" }}。仍可查看差异并保存，保存前会自动备份。</span></div>
        <template v-else-if="!check.ok">
          <div class="hk-row hk-wrap">
            <CircleAlert class="ic hk-red" /><b>语法预检未通过</b><span v-if="errorLine" class="tag sm conf">第 {{ errorLine }} 行出错</span>
            <span class="hk-grow" />
            <Btn v-if="errorLine" variant="out" size="xs" @click="h.jumpTo(errorLine)">跳到第 {{ errorLine }} 行</Btn>
            <Btn variant="out" size="xs" @click="h.runCheck()"><RefreshCw class="ic sm" />重新检查</Btn>
            <Btn v-if="ed.data.exists" variant="out" size="xs" @click="h.dlg = { kind: 'backups' }">回滚到上一版</Btn>
          </div>
          <pre class="selectable">{{ raw }}</pre>
        </template>
        <div v-else class="hk-row hk-wrap"><Terminal class="ic" /><b>语法预检通过</b><span class="muted">保存前会在 hooks 同目录自动备份</span></div>
        <div v-for="w in check?.warnings ?? []" :key="w" class="hk-row hk-w"><TriangleAlert class="ic" /><span>{{ w }}</span></div>
      </div>
    </template>
  </div>
</template>
