<script setup lang="ts">
import { ShieldAlert } from "lucide-vue-next";
import { t } from "../../../i18n";

/** The text a refused person sees; `hook` adds how their client shows it. */
defineProps<{ label: string; hook?: "start-commit" | "pre-commit"; note?: string }>();
const text = defineModel<string>({ required: true });
</script>

<template>
  <div class="hk-sect">
    <label class="hk-field">
      <span class="hk-label">{{ t("被拦的人会看到的文字") }}<small>{{ note ?? t("{n} 字", { n: text.length }) }}</small></span>
      <textarea v-model="text" class="ta2" maxlength="1000" :aria-label="label" />
    </label>
    <div v-if="hook" class="hk-reject">
      <div><ShieldAlert aria-hidden="true" />{{ t("提交人客户端显示效果") }}</div>
      <pre data-preview="reject">svn: E165001: Commit blocked by {{ hook }} hook (exit code 1) with output:
{{ text }}</pre>
    </div>
  </div>
</template>
