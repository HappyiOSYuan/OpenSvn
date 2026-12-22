<script setup lang="ts">
import { t } from "../../i18n";
import { ArrowLeft, X } from "lucide-vue-next";
import Btn from "../ui/Btn.vue";
import { useTmStore } from "../../stores/timemachine";

/** 抽屉步骤视图的头：返回 + 标题（可带一行副标题）+ 关闭。 */
defineProps<{ title: string; sub?: string; disabled?: boolean }>();
const tm = useTmStore();
</script>

<template>
  <div class="tm-h step">
    <Btn variant="ghost" size="sm" icon :title="t('返回')" :disabled="disabled" @click="tm.back()"><ArrowLeft /></Btn>
    <div class="tm-ht">
      <h3 class="trunc">{{ title }}</h3>
      <div v-if="sub" class="tm-hs trunc">{{ sub }}</div>
    </div>
    <span class="tm-sp" />
    <Btn variant="ghost" size="sm" icon :title="t('关闭')" :disabled="disabled" @click="tm.close()"><X /></Btn>
  </div>
</template>
