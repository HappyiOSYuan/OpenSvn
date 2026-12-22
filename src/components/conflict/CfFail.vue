<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, RotateCcw, X } from "lucide-vue-next";
import Btn from "../ui/Btn.vue";

/** 行内错误条（handoff 3.12）：标题 600 + 一行等宽原文 + 重试 / 重新打开 + x。 */
defineProps<{ title: string; raw: string; stale?: boolean; canRetry?: boolean }>();
defineEmits<{ retry: []; reopen: []; close: [] }>();
</script>

<template>
  <Transition name="cf-err" appear>
    <div class="cf-err" role="alert">
      <CircleAlert class="ic" />
      <div class="cf-err-b">
        <b>{{ title }}</b>
        <pre class="cf-err-raw">{{ raw }}</pre>
      </div>
      <Btn v-if="stale" variant="red-soft" size="sm" @click="$emit('reopen')"><RotateCcw class="ic" />{{ t('重新打开') }}</Btn>
      <Btn v-else-if="canRetry" variant="red-soft" size="sm" @click="$emit('retry')"><RotateCcw class="ic" />{{ t('重试') }}</Btn>
      <Btn variant="ghost" size="sm" icon :aria-label="t('关闭')" @click="$emit('close')"><X /></Btn>
    </div>
  </Transition>
</template>
