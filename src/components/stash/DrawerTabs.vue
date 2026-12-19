<script setup lang="ts">
import { X } from "lucide-vue-next";
import { computed } from "vue";
import { useStashStore } from "../../stores/stash";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";

/** 抽屉头：「时光机 5 | 贮藏 2」分段 + 关闭（handoff 2.4）。 */
const tm = useTmStore();
const st = useStashStore();
const options = computed(() => [
  { value: "tm" as const, label: `时光机${tm.list.length ? " " + tm.list.length : ""}` },
  { value: "stash" as const, label: `贮藏${st.count ? " " + st.count : ""}` },
]);
function pick(t: "tm" | "stash") {
  if (t !== tm.tab) void st.openTab(t);
}
</script>

<template>
  <div class="tm-h">
    <Seg class="dtab" :options="options" :model-value="tm.tab" aria-label="时光机或贮藏" @update:model-value="pick" />
    <span class="tm-sp" />
    <Btn variant="ghost" size="sm" icon title="关闭" @click="tm.close()"><X /></Btn>
  </div>
</template>
