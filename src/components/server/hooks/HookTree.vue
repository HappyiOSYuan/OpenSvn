<script setup lang="ts">
import { CircleAlert, FileCode, FileText, ListChecks, PanelLeft, Plus, Search, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import "../../../styles/people.css";
import type { HookEntry } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { POST_HOOKS, PRE_HOOKS, isHook, stateTag } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import ErrLine from "../ErrLine.vue";
import HookTag from "./HookTag.vue";
import Toggle from "./Toggle.vue";
import { listText, t } from "../../../i18n";

const h = useHooksStore();
const q = ref("");
const match = (...s: string[]) => !q.value.trim() || s.some((x) => x.toLowerCase().includes(q.value.trim().toLowerCase()));

const dirtyName = computed(() => (h.editorDirty ? h.ed?.name : ""));
function row(hook: (typeof PRE_HOOKS)[number]) {
  const name = hook.name;
  const form = h.formOf(name);
  const state = form?.state ?? "none";
  const slot = h.slot(name);
  const draft = h.draftOn === name;
  const error = state === "error" || state === "sample";
  const cfg = h.drafts[name];
  const on = draft || (state !== "none" && state !== "disabled");
  return {
    name,
    title: hook.title,
    tag: stateTag(draft ? "draft" : state, name, !!cfg && "log" in cfg && !cfg.notify?.enabled),
    error,
    on,
    kind: draft ? ("draft" as const) : error ? ("error" as const) : state === "no_rule" ? ("empty" as const) : undefined,
    known: !!form,
    dirty: h.formDirty(name) || draft || (!!dirtyName.value && dirtyName.value === (slot.live ?? slot.off)?.name),
  };
}
const groups = computed(() =>
  [
    { label: t("操作前，可拦截（5）"), list: PRE_HOOKS },
    { label: t("操作后，仅记录通知（4）"), list: POST_HOOKS },
  ].map((g) => ({ label: g.label, list: g.list.filter((x) => match(x.name, x.title)).map(row) })),
);
/** A switched off standard hook is its row above, not a file of its own. */
const files = computed(() =>
  (h.files?.files ?? []).filter((f) => f.exists && f.kind !== "backup" && f.kind !== "standard" && !(f.disabled && isHook(f.hook ?? "")) && match(f.name)),
);
const order = (f: HookEntry) => (f.opensvn ? 0 : f.kind === "original" ? 1 : f.kind === "template" ? 2 : 3);
const others = computed(() => [...files.value].sort((a, b) => order(a) - order(b) || a.name.localeCompare(b.name)));
const sub = (f: HookEntry) =>
  f.disabled ? t("已停用") : f.opensvn ? t("OpenSvn 脚本") : f.kind === "original" ? t("原有脚本，规则通过后运行") : f.kind === "template" ? t("SVN 原样示例，只读参考") : t("辅助文件");

const summary = computed(() => {
  const list = h.forms?.hooks ?? [];
  if (!list.length) return "";
  if (list.every((f) => f.state === "none")) return t("尚未启用任何钩子");
  const count = (s: string) => list.filter((f) => f.state === s).length;
  const block = list.filter((f) => f.state === "active" && !f.hook.startsWith("post-")).length;
  const parts = [
    block ? t("{n} 拦截", { n: block }) : "",
    count("no_rule") ? t("{n} 无规则", { n: count("no_rule") }) : "",
    count("manual") ? t("{n} 手工脚本", { n: count("manual") }) : "",
    count("error") ? t("{n} 出错", { n: count("error") }) : "",
    count("sample") ? t("{n} 示例脚本", { n: count("sample") }) : "",
    count("custom") ? t("{n} 自己的脚本", { n: count("custom") }) : "",
  ].filter(Boolean);
  return parts.length ? listText(parts) : t("没有在拦截的钩子");
});
const overview = computed(() => !h.sel && !h.sim);
const current = (name: string) => h.sel === name && !h.sim;
</script>

<template>
  <div class="paper hk-reg">
    <div class="ph hk-reg-h">
      <h3>{{ t("钩子目录") }}</h3>
      <span class="hk-tag is-neu">9</span>
      <span class="sp" />
      <Btn variant="ghost" size="xs" icon :title="t('新建钩子或脚本')" :aria-label="t('新建钩子或脚本')" @click="h.dlg = { kind: 'new' }"><Plus class="ic" /></Btn>
      <Btn variant="ghost" size="xs" icon :title="t('收起文件列表')" :aria-label="t('收起文件列表')" @click="h.rail = false"><PanelLeft class="ic" /></Btn>
    </div>
    <div class="hk-search">
      <label class="search-box"><Search class="ic" /><input v-model="q" class="input" type="text" spellcheck="false" :placeholder="t('筛选钩子或脚本')" :aria-label="t('筛选钩子或脚本')" />
        <button v-if="q" type="button" class="hk-clear" :aria-label="t('清空筛选')" @click="q = ''"><X /></button></label>
    </div>
    <ErrLine v-if="h.filesError" :text="h.filesError" class="hk-reg-e" />
    <nav class="hk-list" :aria-label="t('钩子分类列表')">
      <div :class="['hk-item', { cur: overview }]" role="button" tabindex="0" data-hook="overview" :aria-current="overview" @click="h.select('')" @keydown.enter.prevent="h.select('')" @keydown.space.prevent="h.select('')">
        <ListChecks class="hk-item-ic" />
        <span class="hk-item-t"><b>{{ t("总览") }}</b><span class="hk-sub"><span>{{ summary }}</span></span></span>
      </div>
      <template v-for="(g, i) in groups" :key="i">
        <div class="hk-group"><span>{{ g.label }}</span><span>{{ t("开关") }}</span></div>
        <div v-for="s in g.list" :key="s.name" :class="['hk-item', { cur: current(s.name), 'is-err': s.error }]" role="button" tabindex="0" :data-hook="s.name" :aria-current="current(s.name)" @click="h.select(s.name)" @keydown.enter.prevent="h.select(s.name)" @keydown.space.prevent="h.select(s.name)">
          <span class="hk-item-t">
            <span class="hk-item-top"><CircleAlert v-if="s.error" class="hk-err-ic" aria-hidden="true" /><b :title="s.title">{{ s.title }}</b><span v-if="s.dirty" class="hk-dirty" :title="t('有未保存改动')" /></span>
            <span class="hk-sub"><code>{{ s.name }}</code><HookTag v-if="s.known" :tone="s.tag.tone" :text="s.tag.text" /></span>
          </span>
          <Toggle :on="s.on" :kind="s.kind" :disabled="!s.known || h.busy === 'toggle' || h.busy === 'form'" :label="s.on ? t('停用 {name}', { name: s.name }) : t('启用 {name}', { name: s.name })" @toggle="h.toggle(s.name)" />
        </div>
      </template>
      <template v-if="others.length">
        <div class="hk-group"><span>{{ t("原有脚本与示例") }}</span></div>
        <div v-for="f in others" :key="f.name" :class="['hk-item hk-file', { cur: current(f.name) }]" role="button" tabindex="0" :data-file="f.name" :aria-current="current(f.name)" :title="f.name" @click="h.select(f.name, true)" @keydown.enter.prevent="h.select(f.name, true)" @keydown.space.prevent="h.select(f.name, true)">
          <component :is="f.kind === 'template' ? FileText : FileCode" class="hk-item-ic" />
          <span class="hk-item-t">
            <span class="hk-item-top"><b class="mono">{{ f.name }}</b><span v-if="dirtyName === f.name" class="hk-dirty" :title="t('有未保存改动')" /></span>
            <span class="hk-sub"><span>{{ sub(f) }}</span></span>
          </span>
        </div>
      </template>
    </nav>
  </div>
</template>
