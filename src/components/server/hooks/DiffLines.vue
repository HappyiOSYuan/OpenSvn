<script setup lang="ts">
import { computed } from "vue";
import { diffRows } from "./diffLines";
import { t } from "../../../i18n";

const props = defineProps<{ diff: string }>();
const rows = computed(() => diffRows(props.diff));
</script>

<template>
  <div class="hk-diff" tabindex="0" :aria-label="t('差异')">
    <div v-for="(r, i) in rows" :key="i" :class="['hk-dl', r.t]"><span class="g">{{ r.n }}</span><span class="s">{{ r.t === "add" ? "+" : r.t === "del" ? "-" : "" }}</span><span class="c">{{ r.s || " " }}</span></div>
    <div v-if="!rows.length" class="hk-dl"><span class="g" /><span class="s" /><span class="c">{{ t("没有差异") }}</span></div>
  </div>
</template>
