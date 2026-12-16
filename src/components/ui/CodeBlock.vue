<script setup lang="ts">
import { Check, Copy, Terminal } from "lucide-vue-next";
import { onBeforeUnmount, ref } from "vue";
import Btn from "./Btn.vue";
import { copyText } from "../../utils/clipboard";

const props = defineProps<{ code: string; prompt?: boolean; wrap?: boolean }>();
const copied = ref(false);
let timer = 0;

async function copy() {
  await copyText(props.code);
  copied.value = true;
  window.clearTimeout(timer);
  timer = window.setTimeout(() => (copied.value = false), 1500);
}
onBeforeUnmount(() => window.clearTimeout(timer));
</script>

<template>
  <div class="cmd-box code-block">
    <span v-if="prompt" class="cmd-prefix">
      <Terminal class="ic sm" aria-hidden="true" /><span class="cmd-code">{{ code }}</span>
    </span>
    <span v-else :class="['cmd-code', { wrap }]">{{ code }}</span>
    <Btn size="xs" @click="copy">
      <Check v-if="copied" class="ic sm" /><Copy v-else class="ic sm" />{{ copied ? "已复制" : "复制" }}
    </Btn>
  </div>
</template>
