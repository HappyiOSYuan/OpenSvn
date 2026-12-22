<script setup lang="ts">
import { Check, Copy } from "lucide-vue-next";
import { onBeforeUnmount, ref } from "vue";
import { copyText } from "../../utils/clipboard";
import Btn from "../ui/Btn.vue";
import { t } from "../../i18n";

/** 复制按钮：点后换成勾（240ms 弹簧），1200ms 后换回。 */
const props = defineProps<{ text: string | (() => string); title?: string; label?: string }>();
const done = ref(false);
let timer = 0;
async function copy() {
  await copyText(typeof props.text === "function" ? props.text() : props.text);
  done.value = true;
  window.clearTimeout(timer);
  timer = window.setTimeout(() => (done.value = false), 1200);
}
onBeforeUnmount(() => window.clearTimeout(timer));
</script>

<template>
  <Btn variant="ghost" size="xs" :icon="!label" :class="{ 'cp-ok': done }" :title="title ?? t('复制')" :aria-label="title ?? t('复制')" @click.stop="copy">
    <Check v-if="done" class="ic" /><Copy v-else class="ic" />{{ label ? (done ? t("已复制") : label) : "" }}
  </Btn>
</template>
