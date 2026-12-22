<script setup lang="ts">
import { ScrollText } from "lucide-vue-next";
import { useCmdlogStore } from "../../stores/cmdlog";
import Btn from "./Btn.vue";
import { t } from "../../i18n";

/** 报错原文标题行右边的「在命令记录里看」：打开命令记录，选中最近一条失败的命令。 */
const emit = defineEmits<{ open: [] }>();
const log = useCmdlogStore();
async function go() {
  emit("open");
  await log.openLatestFailed();
}
</script>

<template>
  <Btn variant="link" size="xs" class="raw-lk" @click.stop="go"><ScrollText class="ic" />{{ t("在命令记录里看") }}</Btn>
</template>
