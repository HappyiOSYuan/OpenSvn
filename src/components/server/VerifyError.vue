<script setup lang="ts">
import type { VerifyResult } from "../../api/types";
import CopyBtn from "./CopyBtn.vue";
import { listText, t } from "../../i18n";

/** What svnadmin said about a broken repository or backup. */
defineProps<{ title: string; result: VerifyResult }>();
</script>

<template>
  <div class="verify-err-box">
    <div class="verify-err-h">
      <b>{{ title }}</b>
      <span class="sp" />
      <CopyBtn :text="result.message" :title="t('复制原文')" :label="t('复制原文')" />
      <slot />
    </div>
    <div v-if="result.failed_revisions.length > 1" class="verify-err-revs">{{ t("出错的版本：{list}", { list: listText(result.failed_revisions.map((n) => `r${n}`)) }) }}</div>
    <pre class="selectable">{{ result.message }}</pre>
  </div>
</template>
