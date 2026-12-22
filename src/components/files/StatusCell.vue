<script setup lang="ts">
import { t } from "../../i18n";
import { EyeOff, FilePenLine } from "lucide-vue-next";
import { computed } from "vue";
import type { DirItem } from "../../api/types";
import { STATUS } from "../../utils/files";
import { parentOf } from "../../utils/files";

/** The state column of one row: badge, word, rename-pair tag, property mark, external / switched tags and the change count of a directory. */
const props = defineProps<{ item: DirItem; pair?: boolean; count?: number | null; conf?: number | null; pop?: boolean }>();

const moved = computed(() => props.item.copied && props.item.status === "added");
const movedWord = computed(() => {
  const from = props.item.moved_from;
  if (!from) return t("复制");
  return parentOf(from) === parentOf(props.item.path) ? t("改名") : t("移动");
});
const st = computed(() => STATUS[props.item.status]);
const propsOnly = computed(() => props.item.prop_status === "modified" && props.item.status === "normal");
const showProp = computed(() => props.item.prop_status === "modified" && props.item.status !== "conflicted");
const countTip = computed(() => {
  const n = props.count ?? 0;
  const c = props.conf ?? 0;
  return c ? t("里面有 {n} 处本地改动，其中 {c} 处冲突", { n, c }) : t("里面有 {n} 处本地改动", { n });
});
const showCount = computed(() => (props.count ?? 0) > 0 && props.item.status !== "unversioned" && props.item.status !== "ignored");
</script>

<template>
  <span v-if="item.status === 'excluded'" class="xtag"><EyeOff />{{ t("已排除") }}</span>
  <template v-else-if="moved">
    <span class="badge A plus" :title="t('新增（带历史）')">A</span><span class="st-w dim">{{ movedWord }}</span>
  </template>
  <template v-else-if="st && item.status !== 'external'">
    <span :class="['badge', st.cls]" :title="st.long">{{ st.letter }}</span>
    <span v-if="!pair" :class="['st-w', item.status === 'conflicted' ? 'nm-conf' : 'dim']">{{ st.word }}</span>
  </template>
  <span v-if="pair" class="pairtag" :title="t('和另一个文件大小相同、内容一致')"><FilePenLine />{{ t("可能改名") }}</span>
  <template v-if="showProp">
    <span :class="['badge P', { pop }]" :title="t('属性已修改')">P</span><span v-if="propsOnly" class="st-w dim">{{ t("属性") }}</span>
  </template>
  <span v-if="item.status === 'external'" class="tag neu xs">{{ t("外部") }}</span>
  <span v-if="item.switched" class="tag neu xs">{{ t("已切换") }}</span>
  <span v-if="showCount" :class="['fcnt', { conf: (conf ?? 0) > 0 }]" :title="countTip"><i />{{ count }}</span>
</template>
