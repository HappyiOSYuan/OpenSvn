<script setup lang="ts">
import { PanelLeft } from "lucide-vue-next";
import { useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";
import { t } from "../../../i18n";

/** The 48px header of the right pane: title and tags, buttons in #acts. */
defineProps<{ title?: string; code?: string; file?: boolean }>();
const h = useHooksStore();
</script>

<template>
  <div class="hk-ph">
    <Btn v-if="!h.rail" variant="ghost" size="sm" icon :title="t('展开文件列表')" :aria-label="t('展开文件列表')" @click="h.rail = true"><PanelLeft class="ic" /></Btn>
    <div class="hk-ph-t">
      <slot name="before" />
      <h3 v-if="title" :class="{ 'is-file': file }" :title="title">{{ title }}</h3>
      <span v-if="code" class="hk-ph-code">{{ code }}</span>
      <slot />
    </div>
    <div class="hk-ph-a"><slot name="acts" /></div>
  </div>
</template>
