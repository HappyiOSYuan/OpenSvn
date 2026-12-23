<script setup lang="ts">
import { Ban, TriangleAlert } from "lucide-vue-next";
import Btn from "../../ui/Btn.vue";
import { useHooksStore } from "../../../stores/hooks";
import { t } from "../../../i18n";

/** 还开着的原样 SVN 示例：一次全列出来，一次全换掉（只修一个，下一个还会拦）。 */
const h = useHooksStore();
const consequence = (name: string) =>
  name.startsWith("post-") ? t("操作能成功，但会有警告") : name.endsWith(".local") ? t("由 pre-commit 运行，会拒绝所有提交") : t("会拒绝所有提交");
</script>

<template>
  <div v-if="h.samples.length" class="me-strip hk-warn hk-sample" role="alert">
    <TriangleAlert class="ic" />
    <div class="hk-sample-b">
      <span>{{ t("下面这些钩子还是原样的 SVN 示例，它们要用的程序并不存在：") }}</span>
      <div v-for="f in h.samples" :key="f.name" class="hk-sample-r" :data-sample="f.name">
        <b>{{ f.name }}</b><span>{{ consequence(f.name) }}</span>
        <Btn variant="ghost" size="xs" :disabled="!!h.busy" :aria-label="t('停用 {name}', { name: f.name })" @click="h.disableSample(f.name)"><Ban class="ic sm" />{{ t("停用") }}</Btn>
      </div>
      <div class="hk-sample-f">
        <Btn variant="primary" size="sm" :loading="h.busy === 'sample'" :disabled="!!h.busy" @click="h.useDefaults()">{{ t("换成能用的脚本") }}</Btn>
        <span>{{ t("钩子保持启用，原文件先备份。") }}</span>
      </div>
    </div>
  </div>
</template>
