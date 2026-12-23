<script setup lang="ts">
import { T } from "../../../i18n/T";
import { Ban, FileCode, Play, RefreshCw } from "lucide-vue-next";
import { computed } from "vue";
import type { HookName, PreCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { hookTitle, isPost, stateTag } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import ErrorState from "../../ui/ErrorState.vue";
import Banner from "./Banner.vue";
import DirRuleEditor from "./DirRuleEditor.vue";
import HookActions from "./HookActions.vue";
import HookTag from "./HookTag.vue";
import PaneHead from "./PaneHead.vue";
import PostCommitForm from "./PostCommitForm.vue";
import PostRecordForm from "./PostRecordForm.vue";
import PreCommitForm from "./PreCommitForm.vue";
import PreLockForm from "./PreLockForm.vue";
import PreUnlockForm from "./PreUnlockForm.vue";
import RevpropForm from "./RevpropForm.vue";
import SampleBar from "./SampleBar.vue";
import StartCommitForm from "./StartCommitForm.vue";
import { listText, t } from "../../../i18n";

/** The settings of one of the nine hooks: header, what is wrong with it, its form. */
const h = useHooksStore();
const hook = computed(() => h.sel as HookName);
const title = computed(() => hookTitle(hook.value));
const form = computed(() => h.formOf(hook.value));
const state = computed(() => form.value?.state ?? "none");
const draft = computed(() => h.drafts[hook.value]);
const isDraft = computed(() => h.draftOn === hook.value);
const dirty = computed(() => h.formDirty(hook.value) || isDraft.value);
const tag = computed(() => stateTag(isDraft.value ? "draft" : state.value, hook.value, !!draft.value && "log" in draft.value && !draft.value.notify?.enabled));
const locked = computed(() => state.value === "manual" && hook.value !== "pre-commit");
const rule = computed(() => (hook.value === "pre-commit" && !h.converted ? (draft.value as PreCommitCfg | undefined)?.dirs.find((r) => r.id === h.rule) : undefined));
const BODY = {
  "start-commit": StartCommitForm,
  "pre-commit": PreCommitForm,
  "pre-revprop-change": RevpropForm,
  "pre-lock": PreLockForm,
  "pre-unlock": PreUnlockForm,
  "post-commit": PostCommitForm,
} as const;
const OPERATIONS = computed<Partial<Record<HookName, string>>>(() => ({
  "start-commit": t("提交"),
  "pre-commit": t("提交"),
  "pre-revprop-change": t("修改历史提交说明"),
  "pre-lock": t("锁定"),
  "pre-unlock": t("解锁"),
}));
/** Without this hook SVN itself refuses, so "off" does not mean "everything goes through". */
const revprop = computed(() => hook.value === "pre-revprop-change");
const offText = computed(() =>
  revprop.value
    ? t("没有启用 pre-revprop-change 时，SVN 本来就不允许任何人修改历史提交说明。原有设置保留，随时可以重新开启。")
    : isPost(hook.value)
      ? t("现在不会记录，也不会发通知。原有设置保留，随时可以重新开启。")
      : t("现在所有{op}都会直接放行，原有脚本也不执行。原有设置保留，随时可以重新开启。", { op: OPERATIONS.value[hook.value] ?? "" }),
);
const modified = computed(() => (state.value !== "manual" && !h.converted ? (form.value?.modified ?? []) : []));
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead :title="title" :code="hook">
      <template v-if="dirty"><span class="hk-dirty" :title="t('有未保存改动')" /><span class="hk-tag is-warn">{{ t("未保存") }}</span></template>
      <HookTag v-else-if="form" :tone="tag.tone" :text="tag.text" icon />
      <template #acts><HookActions /></template>
    </PaneHead>
    <ErrorState v-if="!form && h.formsError" :title="t('没能读取钩子设置')" :detail="h.formsError">
      <Btn variant="primary" size="sm" @click="h.refresh()"><RefreshCw class="ic sm inv" />{{ t("重试读取") }}</Btn>
    </ErrorState>
    <component :is="rule ? DirRuleEditor : 'div'" v-else-if="form && draft" :key="rule ? rule.id : hook" v-bind="rule ? { rule } : { class: 'hk-body' }" :inert="h.busy === 'form' || undefined">
      <SampleBar />
      <Banner v-if="h.failed[hook]" tone="err" :title="t('应用改动失败')">
        {{ h.failed[hook] }}<br />{{ t("你填写的内容已完整保留。") }}
        <template #acts><Btn variant="primary" size="sm" :loading="h.busy === 'form'" @click="h.apply(hook)"><RefreshCw class="ic sm inv" />{{ t("重试应用") }}</Btn></template>
      </Banner>
      <Banner v-if="h.formsError" tone="warn" :title="t('没能读取钩子设置')">{{ h.formsError }}</Banner>
      <Banner v-if="h.forms?.accounts_error" tone="warn" :title="t('读不到账号和权限文件')">{{ h.forms.accounts_error }}</Banner>
      <Banner v-if="isDraft" tone="info" :title="t('草稿模式，尚未写入服务器')">
        {{ t("「{title}（{hook}）」还没有创建，不会立即生效。完成下面的设置后点右上角「应用改动」，才会写入并启用。", { title, hook }) }}
      </Banner>
      <Banner v-if="state === 'error'" tone="err" :title="form.error?.line ? t('{title}（{hook}）脚本第 {line} 行有错误', { title, hook, line: form.error.line }) : t('{title}（{hook}）脚本无法运行', { title, hook })">
        {{ form.error?.message }}<br />{{ isPost(hook) ? t("操作能成功，但钩子会报错。") : t("现在会拒绝所有{op}。", { op: OPERATIONS[hook] ?? "" }) }}
        <template #acts>
          <Btn variant="primary" size="sm" @click="h.fix(hook)"><FileCode class="ic sm inv" />{{ t("查看脚本") }}</Btn>
          <Btn variant="out" size="sm" :disabled="!!h.busy" @click="h.toggle(hook)"><Ban class="ic sm" />{{ t("先停用") }}</Btn>
        </template>
      </Banner>
      <Banner v-if="state === 'disabled'" tone="warn" :title="t('{title}（{hook}）已停用', { title, hook })">
        {{ offText }}
        <template #acts><Btn variant="primary" size="sm" :loading="h.busy === 'toggle'" @click="h.toggle(hook)"><Play class="ic sm inv" />{{ t("重新启用") }}</Btn></template>
      </Banner>
      <Banner v-if="state === 'none' && !isDraft && !dirty" tone="info">
        {{ revprop ? t("还没有 pre-revprop-change：SVN 本来就不允许修改历史提交说明。") : t("这个钩子还没有创建。") }}{{ t("下面是默认设置；打开左侧开关或改动任意一项后，点「应用改动」才会写入。") }}
      </Banner>
      <Banner v-if="state === 'custom'" tone="info" :title="t('现在是你自己的脚本')">
        <T k="里面没有 OpenSvn 的规则。可以在下面加规则，应用后原脚本改名为 {file} 保留，仍会接着运行。"><template #file><span class="mono">{{ hook }}.local</span></template></T>
        <template #acts><Btn variant="out" size="sm" @click="h.select(hook, true)">{{ t("查看脚本") }}</Btn></template>
      </Banner>
      <Banner v-if="locked" tone="warn" :icon="FileCode" :title="t('脚本被手工改过，当前无法按表单解析')">
        {{ t("服务器上的 {files} 被手动改过，表单已锁定。可以继续在脚本编辑器里维护，或恢复为表单管理（恢复前会自动备份）。", { files: listText(form.modified) }) }}
        <template #acts>
          <Btn variant="primary" size="sm" @click="h.fix(hook)"><FileCode class="ic sm inv" />{{ t("编辑脚本") }}</Btn>
          <Btn variant="out" size="sm" :loading="h.busy === 'form'" @click="h.restoreForm(hook)">{{ t("恢复为表单管理") }}</Btn>
        </template>
      </Banner>
      <Banner v-if="state === 'no_rule' && !dirty" tone="warn" :title="t('这个钩子已开启，但还没有设置任何规则')">
        {{ isPost(hook) ? t("现在什么都不记录，也不发通知。设置下面的内容并应用后才会开始。") : t("现在所有{op}请求都会直接放行。设置下面的规则并应用后才会开始拦截。", { op: OPERATIONS[hook] ?? "" }) }}
      </Banner>
      <Banner v-if="modified.length" tone="warn" :title="t('脚本被手动改过')">
        <T k="{files}。应用改动会覆盖它们，覆盖前会先备份。"><template #files><span class="mono">{{ listText(modified) }}</span></template></T>
      </Banner>
      <Banner v-if="form.permission_issues.length" tone="warn" :title="t('运行 svnserve 的账号可能用不了这些文件')">
        <T k="{files}。重新保存一次会改回 755 / 644。"><template #files><span class="mono">{{ listText(form.permission_issues) }}</span></template></T>
        <template #acts><Btn variant="out" size="sm" :disabled="!!h.busy" @click="h.resave(hook)">{{ t("重新保存") }}</Btn></template>
      </Banner>

      <fieldset class="hk-form" :disabled="locked">
        <template v-if="!rule">
          <component :is="BODY[hook as keyof typeof BODY]" v-if="hook in BODY" />
          <PostRecordForm v-else :hook="hook as 'post-lock'" />
        </template>
      </fieldset>

      <Banner v-if="form.local_script && !rule && state !== 'custom'" :icon="FileCode">
        <T v-if="isPost(hook)" k="服务器会接着运行原有脚本 {file}。"><template #file><span class="mono">{{ form.local_script }}</span></template></T>
        <T v-else k="上面的规则通过后，服务器会接着运行原有脚本 {file}。"><template #file><span class="mono">{{ form.local_script }}</span></template></T>
        <template #acts><Btn variant="out" size="xs" @click="h.select(form.local_script, true)">{{ t("查看脚本") }}</Btn></template>
      </Banner>
    </component>
  </div>
</template>
