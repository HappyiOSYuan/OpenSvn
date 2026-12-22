<script setup lang="ts">
import { t } from "../../i18n";
import LogLink from "../ui/LogLink.vue";
import { CircleAlert, CircleCheck, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useTmStore } from "../../stores/timemachine";
import Btn from "../ui/Btn.vue";
import SnapNote from "./SnapNote.vue";
import TmHead from "./TmHead.vue";
import { fileNameOf, hm } from "./tmUtil";

/** 结果步骤（tm handoff 2.7、2.8）：恢复失败、部分失败、撤销更新失败。快照还在，可以重试。 */
const tm = useTmStore();
const r = computed(() => tm.result!);
const snap = computed(() => tm.current);
const isUndo = computed(() => r.value.kind === "undofail" || r.value.kind === "undopartial");
const head = computed(() => {
  const n = snap.value ? hm(snap.value.created_at) : "";
  return isUndo.value ? t("撤销 {n} 的更新", { n }) : t("恢复 {n} 的快照", { n });
});
const sub = computed(() => (isUndo.value ? t("更新前 r{n}", { n: snap.value?.update?.from_rev ?? "" }) : snap.value ? t("{title}之前", { title: snap.value.title }) : ""));
const partial = computed(() => r.value.kind === "partial" || r.value.kind === "undopartial");
const retryLabel = computed(() => (r.value.kind === "partial" ? t("重试 {n} 个文件", { n: r.value.retry.length }) : t("重试")));
</script>

<template>
  <div class="tm-step">
    <TmHead :title="head" :sub="sub" />
    <div class="tm-scroll tm-pad">
      <div class="res">
        <div :class="['res-ic', partial ? 'warn' : 'red']"><TriangleAlert v-if="partial" /><CircleAlert v-else /></div>
        <div>
          <h4>{{ r.title }}</h4>
          <p>{{ r.desc }}</p>
        </div>
      </div>
      <div v-for="f in r.files" :key="f.path" class="rfl" :title="f.path">
        <span :class="f.ok ? 'ok-c' : 'err-c'"><CircleCheck v-if="f.ok" class="ic" /><CircleAlert v-else class="ic" /></span>
        <span class="trunc">{{ fileNameOf(f.path) }}</span>
        <span :class="['act', { bad: !f.ok }]">{{ f.text }}</span>
      </div>
      <div v-if="r.raw.length" class="tm-raw">
        <div class="tm-raw-l rej-lk">{{ r.rawLabel }}<LogLink /></div>
        <pre class="state-code selectable">{{ r.raw.join("\n") }}</pre>
      </div>
      <div v-if="r.busyHint" class="tm-notes"><SnapNote kind="plain" icon="info">{{ t('文件可能正被其他程序打开。关掉它后重试。') }}</SnapNote></div>
    </div>
    <div class="tm-f">
      <Btn variant="out" size="sm" @click="tm.dismissResult()">{{ t('关闭') }}</Btn>
      <Btn variant="primary" size="sm" :disabled="tm.busy !== ''" :loading="tm.busy !== ''" @click="tm.retryResult()">{{ retryLabel }}</Btn>
    </div>
  </div>
</template>
