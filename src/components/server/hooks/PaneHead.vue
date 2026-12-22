<script setup lang="ts">
import { PanelLeft } from "lucide-vue-next";
import { useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";

/** The 48px header of a hook pane: title and tags in the default slot, buttons in #acts. */
const h = useHooksStore();
</script>

<template>
  <div class="hk-ph">
    <Btn v-if="!h.rail" variant="ghost" size="sm" icon title="展开文件列表" aria-label="展开文件列表" @click="h.rail = true"><PanelLeft class="ic" /></Btn>
    <div class="hk-ph-t"><slot /></div>
    <div class="hk-ph-a"><slot name="acts" /></div>
  </div>
</template>
