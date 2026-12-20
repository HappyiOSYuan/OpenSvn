<script setup lang="ts">
import { CircleAlert } from "lucide-vue-next";
import { useServerStore } from "../../stores/server";
import FixBlock from "./FixBlock.vue";

/** 对话框里的一行错误；如果这条错误带命令或路径，下面接着显示。 */
defineProps<{ text: string }>();
const sv = useServerStore();
</script>

<template>
  <div class="errline">
    <div class="sv-fe"><CircleAlert />{{ text }}</div>
    <FixBlock v-if="sv.fixErr" :err="sv.fixErr" />
  </div>
</template>
