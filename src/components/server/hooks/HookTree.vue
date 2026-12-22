<script setup lang="ts">
import { PanelLeft, Plus, Search } from "lucide-vue-next";
import { computed, ref } from "vue";
import "../../../styles/people.css";
import type { HookEntry } from "../../../api/types";
import { STANDARD_HOOKS, useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";
import ErrLine from "../ErrLine.vue";
import Toggle from "./Toggle.vue";

const h = useHooksStore();
const q = ref("");
const all = computed(() => h.files?.files ?? []);
const count = computed(() => all.value.filter((f) => f.exists && f.kind !== "backup").length);
const match = (...s: string[]) => !q.value.trim() || s.some((x) => x.toLowerCase().includes(q.value.trim().toLowerCase()));
const standard = computed(() => STANDARD_HOOKS.filter(([n, t]) => match(n, t)).map(([name, when]) => ({ name, when, ...h.slot(name) })));
/** A switched off standard hook is its row above, not a file of its own. */
const rest = computed(() => all.value.filter((f) => f.exists && f.kind !== "backup" && f.kind !== "standard" && !(f.disabled && STANDARD_HOOKS.some(([n]) => n === f.hook)) && match(f.name)));
const groups = computed(() => {
  const g = (label: string, sub: string, test: (f: HookEntry) => boolean) => ({ label, sub, list: rest.value.filter(test) });
  return [
    g("OpenSvn 写的", "OpenSvn 脚本", (f) => f.opensvn),
    g("原有的", "原有脚本", (f) => !f.opensvn && f.kind === "original"),
    g("示例", "SVN 示例", (f) => !f.opensvn && f.kind === "template"),
    g("其他", "辅助文件", (f) => !f.opensvn && f.kind === "other"),
  ].filter((x) => x.list.length);
});
const dot = (s: (typeof standard.value)[number]) => (s.live ? (s.live.opensvn ? "on" : "ext") : "");
const dirtyName = computed(() => (h.editorDirty ? h.ed?.name : ""));
</script>

<template>
  <div class="paper hk-reg">
    <div class="ph hk-reg-h">
      <h3>钩子目录</h3>
      <span class="tag sm neu hk-num">{{ count }} 个文件</span>
      <span class="sp" />
      <Btn variant="ghost" size="xs" icon title="新建钩子或脚本" aria-label="新建钩子或脚本" @click="h.dlg = { kind: 'new' }"><Plus class="ic" /></Btn>
      <Btn variant="ghost" size="xs" icon title="收起文件列表" aria-label="收起文件列表" @click="h.rail = false"><PanelLeft class="ic" /></Btn>
    </div>
    <div class="hk-search"><label class="search-box"><Search class="ic" /><input v-model="q" class="input" type="text" spellcheck="false" :placeholder="`筛选 ${count} 个文件或标准钩子`" aria-label="筛选钩子文件" /></label></div>
    <ErrLine v-if="h.filesError" :text="h.filesError" class="hk-reg-e" />
    <div class="hk-list">
      <div class="hk-group"><span>标准钩子（9）</span><span>开关</span></div>
      <div v-for="s in standard" :key="s.name" :class="['hk-item', { cur: h.sel === s.name }]" role="button" tabindex="0" :data-hook="s.name" :aria-current="h.sel === s.name" @click="h.select(s.name)" @keydown.enter.prevent="h.select(s.name)" @keydown.space.prevent="h.select(s.name)">
        <span :class="['hk-dot', dot(s)]" />
        <span class="hk-item-t">
          <b>{{ s.name }}</b>
          <span class="hk-sub"><span>{{ s.when }}</span><span v-if="!s.exists" class="hk-chip">未创建</span><span v-else-if="!s.enabled" class="hk-chip">已停用</span></span>
        </span>
        <span v-if="dirtyName && dirtyName === (s.live ?? s.off)?.name" class="hk-dirty" title="有未保存改动" />
        <Toggle :on="s.enabled" :disabled="!s.exists || h.busy === 'toggle'" :label="s.enabled ? `停用 ${s.name}` : `启用 ${s.name}`" :title="s.exists ? (s.enabled ? '点击停用' : '点击启用') : '还没有创建'" @toggle="h.toggle(s.name)" />
      </div>
      <template v-for="g in groups" :key="g.label">
        <div class="hk-group"><span>{{ g.label }}（{{ g.list.length }}）</span></div>
        <div v-for="f in g.list" :key="f.name" :class="['hk-item', { cur: h.sel === f.name }]" role="button" tabindex="0" :aria-current="h.sel === f.name" :title="f.name" @click="h.select(f.name, true)" @keydown.enter.prevent="h.select(f.name, true)" @keydown.space.prevent="h.select(f.name, true)">
          <span :class="['hk-dot', f.opensvn ? 'on' : f.kind === 'original' ? 'ext' : '']" />
          <span class="hk-item-t"><b>{{ f.name }}</b><span class="hk-sub"><span>{{ f.disabled ? "已停用" : g.sub }}</span></span></span>
          <span v-if="dirtyName === f.name" class="hk-dirty" title="有未保存改动" />
        </div>
      </template>
    </div>
  </div>
</template>
