<script setup lang="ts">
import { GitMerge } from "lucide-vue-next";
import type { Component } from "vue";
import { middleEllipsis } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import StatusBadge from "../ui/StatusBadge.vue";

/** 冲突页的确认框（484 宽）：标题 -> 说明 -> 文件卡 -> 红色影响框 -> 灰字替代方案 -> 取消 / 确认。初始焦点在「取消」。 */
withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    desc: string;
    confirmLabel: string;
    busy?: boolean;
    icon?: Component;
    /** 文件卡：文件名、目录，可选的增减行数。 */
    name?: string;
    dir?: string;
    stat?: { added: number; removed: number } | null;
    lossTitle?: string;
    loss?: string[];
    tip?: string;
  }>(),
  { icon: () => GitMerge },
);
const emit = defineEmits<{ confirm: []; close: [] }>();
</script>

<template>
  <Dialog :open="open" :title="title" :width="484" :icon="icon" danger :closable="!busy" :backdrop-close="!busy" @close="emit('close')">
    <p class="dlg-desc cf-d">{{ desc }}</p>
    <div v-if="name" class="cf-fcard">
      <StatusBadge kind="conflict" />
      <div class="fi">
        <b>{{ name }}</b>
        <span v-if="dir" :title="dir">{{ `\u200E${middleEllipsis(dir, 54)}\u200E` }}</span>
      </div>
      <span v-if="stat" class="stat"><span class="plus">+{{ stat.added }}</span><span class="minus">−{{ stat.removed }}</span></span>
    </div>
    <div v-if="loss?.length" class="cf-impact">
      <b>{{ lossTitle }}</b>
      <ul>
        <li v-for="l in loss" :key="l">{{ l }}</li>
      </ul>
    </div>
    <p v-if="tip" class="cf-alt">{{ tip }}</p>
    <template #footer>
      <Btn variant="out" data-autofocus :disabled="busy" @click="emit('close')">取消</Btn>
      <Btn variant="red" :loading="busy" @click="emit('confirm')">{{ confirmLabel }}</Btn>
    </template>
  </Dialog>
</template>
