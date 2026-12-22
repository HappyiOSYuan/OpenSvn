<script setup lang="ts">
import { t } from "../../i18n";
import { Check, Folder } from "lucide-vue-next";
import FileStat from "../ui/FileStat.vue";

/** 工作区列表里的一行文件（按状态和按分组两种视图共用）。 */
defineProps<{
  path: string;
  cat: string;
  /** rowView 的结果：名字、目录、右侧标签。 */
  v: { isDir: boolean; name: string; dir: string; tag: { text: string; cls: string; check?: boolean } | null };
  badge: { cls: string; ch: string; label: string };
  stat?: { added: number; removed: number } | null;
  sel?: boolean;
  focus?: boolean;
  multi?: boolean;
  title?: string;
  /** 文件所在的分组（只读小标记，分组在提交页管理）。 */
  group?: string | null;
  /** 额外的类：gone、back、back-fade、lifted、flash、flash-out */
  extra?: string[];
}>();
defineEmits<{ click: [e: MouseEvent]; contextmenu: [e: MouseEvent]; check: [] }>();
</script>

<template>
  <div
    :class="['ws-row', { sel, focus, multi, cf: cat === 'conflict' }, extra]"
    role="option"
    :aria-selected="!!sel"
    :data-path="path"
    :title="title ?? path"
    @click="$emit('click', $event)"
    @contextmenu="$emit('contextmenu', $event)"
  >
    <span :class="['cb', { on: sel }]" @click.stop="$emit('check')"><Check v-if="sel" class="ic" /></span>
    <span :class="['badge', badge.cls]" :aria-label="badge.label" :title="t('点徽标多选')" @click.stop="$emit('check')">{{ badge.ch }}</span>
    <Folder v-if="v.isDir" class="ic fo" />
    <span :class="['nm trunc', { mono: v.isDir }]">{{ v.name }}</span>
    <span v-if="group" class="ws-grp-tag" :title="t('分组「{group}」，在提交页管理分组', { group })">{{ group }}</span>
    <span class="dir trunc">{{ "\u200E" + v.dir + "\u200E" }}</span>
    <span class="meta">
      <span v-if="v.tag" :class="['tag', v.tag.cls]"><Check v-if="v.tag.check" class="ic" />{{ v.tag.text }}</span>
      <FileStat v-else-if="cat !== 'untracked'" :stat="stat" />
    </span>
  </div>
</template>
