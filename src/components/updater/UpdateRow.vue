<script setup lang="ts">
import { CircleAlert, CircleFadingArrowUp, Download, RotateCw } from "lucide-vue-next";
import { computed } from "vue";
import { useUpdaterStore } from "../../stores/updater";
import { t } from "../../i18n";
import { T } from "../../i18n/T";
import "../../styles/updater.css";

/** 侧栏底部的更新胶囊（设置与版本行之间）：有新版 / 下载中 / 可重启 / 失败。960 宽只剩图标，下载中为环形进度。 */
const up = useUpdaterStore();
const row = computed(() => up.row);
const ver = computed(() => up.version);
const pct = computed(() => {
  const s = up.state;
  return s.kind === "downloading" ? Math.round(s.percent) : 0;
});
const RING = 2 * Math.PI * 10;
const fail = computed(() => {
  const s = up.state;
  return s.kind === "error" && (s.errorKind === "location" || s.phase === "check") ? s : null;
});
const failText = computed(() => {
  const s = up.state;
  if (s.kind !== "error") return "";
  if (s.errorKind === "location") return t("没法自动更新");
  return s.phase === "check" ? t("检查更新失败") : t("更新下载失败");
});
const failTitle = computed(() => (fail.value?.errorKind === "location" ? t("没法自动更新，点开看原因") : t("更新下载失败，点开看原因")));
const title = computed(() => {
  switch (row.value) {
    case "avail":
      return t("OpenSvn {version} 可以更新，点开看更新说明", { version: ver.value });
    case "dl":
      return t("正在下载 OpenSvn {version}，{percent}%", { version: ver.value, percent: pct.value });
    case "ready":
      return t("新版本已下载好，点开重启更新");
    default:
      return failTitle.value;
  }
});
</script>

<template>
  <button v-if="row" type="button" :class="['au-row', `au-${row}`, { 'au-open': up.panelOpen }]" data-au-row aria-haspopup="dialog" :aria-expanded="up.panelOpen" :title="title" @click="up.panelOpen ? up.closePanel() : up.openPanel()">
    <span class="au-ic">
      <CircleFadingArrowUp v-if="row === 'avail'" />
      <template v-else-if="row === 'dl'">
        <Download />
        <svg class="au-ring" viewBox="0 0 24 24" aria-hidden="true"><circle class="rb" cx="12" cy="12" r="10" /><circle class="rc" cx="12" cy="12" r="10" :stroke-dasharray="RING" :stroke-dashoffset="RING * (1 - pct / 100)" /></svg>
      </template>
      <RotateCw v-else-if="row === 'ready'" />
      <CircleAlert v-else />
    </span>
    <span v-if="row === 'avail'" class="au-t"><T k="新版本 {version} 可以更新"><template #version><b>{{ ver }}</b></template></T></span>
    <template v-else-if="row === 'dl'">
      <span class="au-t">{{ t("正在下载 {version}", { version: ver }) }}</span><span class="au-n">{{ pct }}%</span>
      <span class="au-bar"><i :style="{ width: pct + '%' }" /></span>
    </template>
    <span v-else-if="row === 'ready'" class="au-t">{{ t("重启以更新到 {version}", { version: ver }) }}</span>
    <span v-else class="au-t">{{ failText }}</span>
  </button>
</template>
