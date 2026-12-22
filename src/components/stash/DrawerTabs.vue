<script setup lang="ts">
import { t } from "../../i18n";
import { ArchiveRestore, Package, X } from "lucide-vue-next";
import { computed } from "vue";
import { useStashStore } from "../../stores/stash";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";

/** 抽屉头：「时光机 5 | 贮藏 2」分段 + 关闭（handoff 2.4）。 */
const tm = useTmStore();
const st = useStashStore();
const options = computed(() => [
  { value: "tm" as const, label: tm.list.length ? t("时光机 {n}", { n: tm.list.length }) : t("时光机") },
  { value: "stash" as const, label: st.count ? t("贮藏 {n}", { n: st.count }) : t("贮藏") },
]);
function pick(t: "tm" | "stash") {
  if (t !== tm.tab) void st.openTab(t);
}
</script>

<template>
  <div class="tm-h">
    <Seg class="dtab" :options="options" :model-value="tm.tab" :aria-label="t('时光机或贮藏')" @update:model-value="pick" />
    <span class="tm-sp" />
    <Btn variant="ghost" size="sm" icon :title="t('关闭')" @click="tm.close()"><X /></Btn>
  </div>
  <div class="dr-sub"><component :is="tm.tab === 'stash' ? Package : ArchiveRestore" class="ic" /><span>{{ tm.tab === "stash" ? t("把一部分改动挪开，以后再拿回来") : t("OpenSvn 自动存的，退回到操作之前") }}</span></div>
</template>
