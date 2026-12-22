<script setup lang="ts">
import { T } from "../../i18n/T";
import { t } from "../../i18n";
import { TriangleAlert } from "lucide-vue-next";
import { computed, ref } from "vue";
import { usePatchStore } from "../../stores/patch";
import Btn from "../ui/Btn.vue";
import "../../styles/diffplus.css";

/** 打不上的文件，差异上方的警告条：看没打上的部分、删除 .rej。 */
const props = defineProps<{ wcPath: string; file: string }>();
const pt = usePatchStore();
const r = computed(() => pt.rejectOf(props.wcPath, props.file));
const open = ref(false);
const n = computed(() => r.value?.hunks.length ?? 0);
const rejName = computed(() => (r.value?.rej ?? "").split("/").pop());
const first = computed(() => r.value?.hunks[0] ?? null);
const cls = (l: string) => (l.startsWith("+") ? "a" : l.startsWith("-") ? "d" : "");
</script>

<template>
  <div v-if="r" class="dp-rej" role="status">
    <div class="dp-rej-h">
      <TriangleAlert class="ic" />
      <div class="dp-rej-t"><b>{{ t('补丁里有 {n} 处没打上。', { n }) }}</b><T k="存在了 {file}，对照着改完，删掉这个 .rej 文件。"><template #file><span class="mono">{{ rejName }}</span></template></T></div>
      <div class="dp-rej-a">
        <Btn size="xs" :aria-expanded="open" @click="open = !open">{{ open ? t("收起") : t("看没打上的部分") }}</Btn>
        <Btn size="xs" @click="pt.cleanReject(wcPath, file)">{{ t('删除 .rej 文件') }}</Btn>
      </div>
    </div>
    <div :class="['dp-rej-box', { open }]">
      <div>
        <pre v-if="first" class="dp-rej-pre selectable"><span class="mono">{{ first.header }}</span>
<template v-for="(l, i) in first.lines" :key="i"><span :class="cls(l)">{{ l }}</span>
</template></pre>
      </div>
    </div>
  </div>
</template>
