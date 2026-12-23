<script setup lang="ts">
import { ArrowLeft, Check, FileCode, Play } from "lucide-vue-next";
import { computed } from "vue";
import { useHooksStore } from "../../../stores/hooks";
import { isHook } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import { t } from "../../../i18n";

/** 试一下 / 编辑脚本 / 应用改动: the same three, in the same order, on every hook page. */
const h = useHooksStore();
/** The hook the page belongs to ("" for a file that no hook owns). */
const hook = computed(() => {
  const sel = h.sel;
  if (isHook(sel)) return sel;
  if (sel.startsWith("opensvn-")) return "pre-commit";
  const front = sel.replace(/\.(local|tmpl)(\..*)?$/, "");
  return isHook(front) ? front : "";
});
const inScript = computed(() => h.script || (!!h.sel && !isHook(h.sel)));
const form = computed(() => h.formOf(hook.value));
const dirty = computed(() => (inScript.value ? h.editorDirty : h.formDirty(hook.value) || h.draftOn === hook.value));
const applying = computed(() => h.busy === "form" || h.busy === "save");
const applied = computed(() => {
  if (dirty.value) return false;
  if (inScript.value) return !!h.ed?.data?.exists;
  const state = form.value?.state;
  return !!state && !["none", "disabled", "custom", "sample"].includes(state);
});
const why = computed(() => (!inScript.value && dirty.value && isHook(hook.value) ? h.problem(hook.value) : ""));
const can = computed(() => {
  if (!dirty.value || applying.value) return false;
  if (inScript.value) return !h.ed?.check || h.ed.check.ok;
  return !why.value;
});
const title = computed(() => why.value || (applied.value && !inScript.value ? t("表单里的内容已经应用到服务器") : undefined));
function apply() {
  if (inScript.value) void h.save();
  else if (isHook(hook.value)) void h.apply(hook.value);
}
</script>

<template>
  <Btn variant="out" size="sm" :disabled="applying" @click="h.sim = true"><Play class="ic sm" />{{ t("试一下") }}</Btn>
  <Btn v-if="hook" variant="out" size="sm" :class="{ 'hk-pressed': inScript }" :disabled="applying" :aria-pressed="inScript" @click="h.select(hook, !inScript)">
    <component :is="inScript ? ArrowLeft : FileCode" class="ic sm" />{{ inScript ? t("返回设置") : t("编辑脚本") }}
  </Btn>
  <Btn variant="primary" size="sm" :disabled="!can" :loading="applying" :title="title" @click="apply">
    <Check v-if="!applying" class="ic sm inv" />{{ applying ? t("应用中…") : applied ? t("已应用") : t("应用改动") }}
  </Btn>
</template>
