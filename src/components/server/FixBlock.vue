<script setup lang="ts">
import { computed } from "vue";
import type { CommandError } from "../../api/types";
import CopyBtn from "./CopyBtn.vue";
import { t } from "../../i18n";

/** 错误里带的服务器路径、可复制的命令和一句说明（remote_permission、server_busy、tool_missing）。命令由用户自己去服务器上运行。 */
const props = defineProps<{ err: CommandError; compact?: boolean }>();
const note = computed(() => props.err.fix_note || (props.err.fix_command?.startsWith("sudo") ? t("OpenSvn 不会替你执行 sudo，请在服务器的终端里运行") : ""));
</script>

<template>
  <div v-if="err.path || err.fix_command" class="fixb">
    <div v-if="err.path" class="fixb-p"><span class="muted">{{ t("服务器上的路径") }}</span><span class="mono">{{ err.path }}</span><CopyBtn :text="err.path" :title="t('复制路径')" /></div>
    <template v-if="err.fix_command">
      <div class="sv-cmd"><span class="mono">{{ err.fix_command }}</span><CopyBtn :text="err.fix_command" :title="t('复制命令')" /></div>
      <div v-if="note" class="muted fixb-n">{{ note }}</div>
    </template>
  </div>
</template>
