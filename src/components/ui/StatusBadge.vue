<script setup lang="ts">
import { computed } from "vue";
import { t } from "../../i18n";

type Kind = "conflict" | "prop" | "modified" | "added" | "untracked" | "missing" | "deleted";
const props = defineProps<{ kind: Kind }>();

const META: Record<Kind, [() => string, string]> = {
  conflict: [() => t("冲突"), "C"],
  prop: [() => t("属性列 C"), "C"],
  modified: [() => t("修改", { ctx: "status" }), "M"],
  added: [() => t("新增"), "A"],
  untracked: [() => t("未跟踪"), "?"],
  missing: [() => t("缺失"), "!"],
  deleted: [() => t("删除", { ctx: "status" }), "D"],
};
const meta = computed(() => [META[props.kind][0](), META[props.kind][1]]);
</script>

<template>
  <span :class="['st', `st-${kind}`]" :title="meta[0]">{{ meta[1] }}</span>
</template>
