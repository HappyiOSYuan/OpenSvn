<script setup lang="ts">
import { Check, Search, User, Users, X } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";
import Banner from "./Banner.vue";
import { listText, t } from "../../../i18n";

/** Search and tick accounts and groups; the choice applies at once. */
const props = defineProps<{ open: boolean; title: string }>();
const emit = defineEmits<{ close: [] }>();
const model = defineModel<string[]>({ required: true });
const h = useHooksStore();
const sv = useServerStore();
const q = ref("");
const tab = ref<"all" | "group" | "user" | "on">("all");
const MAX = 60;
watch(
  () => props.open,
  (v) => v && ((q.value = ""), (tab.value = "all")),
);

interface Item {
  id: string;
  group: boolean;
  sub: string;
}
/** Only built while the dialog is open: 200 accounts and 30 groups. */
const items = computed<Item[]>(() => {
  const f = h.forms;
  if (!props.open || !f) return [];
  const of = new Map<string, string[]>();
  for (const g of f.groups) for (const m of g.members) of.set(m, [...(of.get(m) ?? []), `@${g.name}`]);
  return [
    ...f.groups.map((g) => ({ id: `@${g.name}`, group: true, sub: t("{n} 位成员", { n: g.members.length }) })),
    ...f.users.map((u) => ({ id: u.name, group: false, sub: [u.enabled ? "" : t("已停用"), listText((of.get(u.name) ?? []).slice(0, 3))].filter(Boolean).join(" ") })),
  ];
});
const none = computed(() => !!h.forms && !h.forms.users.length && !h.forms.groups.length);
const chosen = computed(() => new Set(model.value));
const found = computed(() => {
  const s = q.value.trim().toLowerCase();
  // A name that no longer exists can still be unticked.
  const gone = tab.value === "on" ? model.value.filter((p) => !items.value.some((i) => i.id === p)).map((id) => ({ id, group: id.startsWith("@"), sub: t("账号不存在") })) : [];
  return [...gone, ...items.value].filter(
    (i) => (tab.value === "group" ? i.group : tab.value === "user" ? !i.group : tab.value === "on" ? chosen.value.has(i.id) : true) && (!s || i.id.toLowerCase().includes(s)),
  );
});
const toggle = (id: string) => (model.value = chosen.value.has(id) ? model.value.filter((x) => x !== id) : [...model.value, id]);
const tabs = computed<[typeof tab.value, string][]>(() => [
  ["all", t("全部 {n}", { n: items.value.length })],
  ["group", t("组 {n}", { n: h.forms?.groups.length ?? 0 })],
  ["user", t("用户 {n}", { n: h.forms?.users.length ?? 0 })],
  ["on", t("已选 {n}", { n: model.value.length })],
]);
function arrows(e: KeyboardEvent) {
  const rows = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("[role=option]")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  rows[Math.max(0, Math.min(rows.length - 1, at + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
}
function toAccounts() {
  emit("close");
  sv.tab = "acl";
}
</script>

<template>
  <Dialog :open="open" :title="title" :width="520" @close="emit('close')">
    <template v-if="none">
      <Banner tone="warn" :title="t('这个仓库还没有账号')">{{ h.forms?.accounts_error ?? t("请先到「用户与权限」创建仓库账号与分组，创建后即可在这里搜索并勾选。") }}</Banner>
      <div class="hk-pick-empty"><Btn variant="primary" size="sm" @click="toAccounts"><Users class="ic sm inv" />{{ t("前往用户与权限") }}</Btn></div>
    </template>
    <div v-else class="hk-pick">
      <label class="search-box">
        <Search class="ic" />
        <input v-model="q" class="input" type="text" spellcheck="false" data-autofocus :placeholder="t('搜索 {users} 位用户或 {groups} 个组', { users: h.forms?.users.length ?? 0, groups: h.forms?.groups.length ?? 0 })" :aria-label="t('搜索用户或组')" />
        <button v-if="q" type="button" class="hk-clear" :aria-label="t('清空搜索')" @click="q = ''"><X /></button>
      </label>
      <div class="hk-pick-tabs">
        <button v-for="x in tabs" :key="x[0]" type="button" :class="{ on: tab === x[0] }" :aria-pressed="tab === x[0]" @click="tab = x[0]">{{ x[1] }}</button>
      </div>
      <div class="hk-pick-list" role="listbox" aria-multiselectable="true" :aria-label="t('账号与组')" @keydown.down.prevent="arrows" @keydown.up.prevent="arrows">
        <button v-for="i in found.slice(0, MAX)" :key="i.id" type="button" role="option" :aria-selected="chosen.has(i.id)" :class="{ on: chosen.has(i.id) }" @click="toggle(i.id)">
          <span class="hk-cbx" aria-hidden="true"><Check v-if="chosen.has(i.id)" /></span>
          <component :is="i.group ? Users : User" class="ic sm" aria-hidden="true" />
          <span class="hk-pick-n">{{ i.id }}</span>
          <span class="hk-pick-s">{{ i.sub }}</span>
        </button>
        <div v-if="!found.length" class="hk-pick-empty">
          <span>{{ q ? t("没有找到匹配「{query}」的账号或组", { query: q }) : t("还没有选任何账号或组") }}</span>
          <Btn v-if="q" variant="out" size="xs" @click="q = ''">{{ t("清空搜索条件") }}</Btn>
        </div>
        <p v-if="found.length > MAX" class="hk-pick-more">{{ t("共匹配 {n} 项，输入更具体的关键词", { n: found.length }) }}</p>
      </div>
    </div>
    <template #footer>
      <span class="hk-muted hk-pick-count">{{ t("已选 {n} 项", { n: model.length }) }}</span>
      <Btn v-if="model.length" variant="ghost" @click="model = []">{{ t("清空已选") }}</Btn>
      <Btn variant="primary" @click="emit('close')"><Check class="ic sm inv" />{{ t("完成") }}</Btn>
    </template>
  </Dialog>
</template>
