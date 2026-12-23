<script setup lang="ts">
import { Plus, User, Users, X } from "lucide-vue-next";
import { computed, ref } from "vue";
import { useHooksStore } from "../../../stores/hooks";
import { isGroup } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import AccountPicker from "./AccountPicker.vue";
import { t } from "../../../i18n";

/** Who is named: chips, and the shared picker behind the button. */
const props = defineProps<{ label: string; hint?: string; add?: string; picker: string; empty?: string; exception?: boolean; max?: number }>();
const list = defineModel<string[]>({ required: true });
const h = useHooksStore();
const open = ref(false);
const all = ref(false);
const limit = computed(() => props.max ?? 8);
const shown = computed(() => (all.value ? list.value : list.value.slice(0, limit.value)));
const hidden = computed(() => list.value.length - shown.value.length);
const known = (p: string) => {
  const f = h.forms;
  if (!f || f.accounts_error) return true;
  return isGroup(p) ? f.groups.some((g) => g.name === p.slice(1)) : f.users.some((u) => u.name === p);
};
const remove = (p: string) => (list.value = list.value.filter((x) => x !== p));
</script>

<template>
  <div class="hk-people" role="group" :aria-label="label">
    <div class="hk-sec-h">
      <span class="hk-sec-t">{{ label }}<small v-if="hint">{{ hint }}</small></span>
      <Btn variant="out" size="xs" @click="open = true"><Plus class="ic sm" />{{ add ?? t("选择人员与组") }}</Btn>
    </div>
    <div class="hk-chips">
      <span v-if="!list.length" class="hk-muted">{{ empty ?? t("没有人") }}</span>
      <span v-for="p in shown" :key="p" :class="['hk-who', { 'is-group': isGroup(p), 'is-exc': exception, 'is-gone': !known(p) }]" :title="known(p) ? p : t('没有这个账号或组：{name}', { name: p })">
        <component :is="isGroup(p) ? Users : User" aria-hidden="true" /><span class="hk-who-n">{{ p }}</span>
        <button type="button" :aria-label="t('移除 {name}', { name: p })" :title="t('移除')" @click="remove(p)"><X /></button>
      </span>
      <template v-if="hidden > 0">
        <span class="hk-more">{{ t("另外 {n} 个", { n: hidden }) }}</span>
        <button type="button" class="hk-who is-add" aria-expanded="false" @click="all = true">{{ t("展开") }}</button>
      </template>
      <button v-else-if="all && list.length > limit" type="button" class="hk-who is-add" aria-expanded="true" @click="all = false">{{ t("收起") }}</button>
    </div>
    <AccountPicker v-model="list" :open="open" :title="picker" @close="open = false" />
  </div>
</template>
