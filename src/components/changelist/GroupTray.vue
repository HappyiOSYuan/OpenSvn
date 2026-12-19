<script setup lang="ts">
import { Check, ChevronDown, Ellipsis, Layers, Package, X } from "lucide-vue-next";
import { nextTick, onMounted, ref, watch } from "vue";
import { MAX_NAME, useClStore } from "../../stores/changelist";
import Btn from "../ui/Btn.vue";

/** 分组托盘（handoff 2.2）：标题行、文件行（默认插槽）、空分组提示、「已贮藏」行；新建 / 改名时标题行变输入框。 */
const props = defineProps<{
  name: string;
  shown: number;
  conflicts: number;
  commitable: number;
  stashed: { id: string; n: number; when: string } | null;
  isNew?: boolean;
  editing?: boolean;
  folded?: boolean;
  /** 拖动中：这个托盘的落点状态。 */
  dragging?: boolean;
  over?: boolean;
  deny?: boolean;
  recv?: boolean;
  gone?: boolean;
}>();
const emit = defineEmits<{ toggle: []; commit: []; menu: [el: HTMLElement]; rename: []; remove: []; openStash: [id: string] }>();
const cl = useClStore();

const input = ref<HTMLInputElement | null>(null);
async function focusInput() {
  await nextTick();
  input.value?.focus();
  input.value?.select();
}
onMounted(() => {
  if (props.editing) void focusInput();
});
watch(
  () => props.editing,
  (e) => {
    if (e) void focusInput();
  },
);

// 数字弹跳：放下 / 贮藏时数量变了
const bump = ref(false);
let bumpTimer = 0;
watch(
  () => props.shown,
  () => {
    bump.value = false;
    window.clearTimeout(bumpTimer);
    void nextTick(() => {
      bump.value = true;
      bumpTimer = window.setTimeout(() => (bump.value = false), 300);
    });
  },
);

function onKey(e: KeyboardEvent) {
  if (e.target !== e.currentTarget) return;
  if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    emit("toggle");
  } else if (e.key === "ArrowLeft" && !props.folded) {
    e.preventDefault();
    cl.toggleFold(props.name, true);
  } else if (e.key === "ArrowRight" && props.folded) {
    e.preventDefault();
    cl.toggleFold(props.name, false);
  } else if (e.key === "F2") {
    e.preventDefault();
    emit("rename");
  } else if (e.key === "Delete" || (e.key === "Backspace" && e.metaKey)) {
    e.preventDefault();
    emit("remove");
  }
}
function onInputKey(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    e.stopPropagation();
    void cl.commitEdit();
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    cl.cancelEdit();
  }
}
</script>

<template>
  <div
    :class="['clg', { over, deny, recv, new: isNew, gone }]"
    role="group"
    :aria-label="`分组 ${name || '新分组'}，${shown} 个文件`"
    :data-drop="isNew ? undefined : `g:${name}`"
    :data-g="isNew ? undefined : name"
  >
    <template v-if="editing && cl.edit">
      <div :class="['clg-h', 'edit', { bad: !!cl.edit.err }]">
        <Layers class="ic gi" />
        <input
          ref="input"
          v-model="cl.edit.value"
          class="clg-in"
          placeholder="分组名称"
          :maxlength="MAX_NAME"
          aria-label="分组名称"
          :aria-invalid="!!cl.edit.err"
          @input="cl.edit.err = null"
          @keydown="onInputKey"
        />
        <Btn variant="ghost" size="xs" icon title="确定（Enter）" @click="cl.commitEdit()"><Check /></Btn>
        <Btn variant="ghost" size="xs" icon title="取消（Esc）" @click="cl.cancelEdit()"><X /></Btn>
      </div>
      <div v-if="cl.edit.err" class="clg-err" role="alert">{{ cl.edit.err }}</div>
      <div v-else class="clg-keys"><kbd>Enter</kbd> 确定　<kbd>Esc</kbd> 取消</div>
    </template>
    <div v-else :class="['clg-h', { fold: folded }]" role="button" tabindex="0" :aria-expanded="!folded" @click="emit('toggle')" @keydown="onKey">
      <ChevronDown class="ic chev" />
      <Layers class="ic gi" />
      <span class="gn">{{ name }}</span>
      <span :class="['ct', { bump }]" :data-ct="name">{{ shown || !stashed ? shown : "" }}</span>
      <span class="sp" />
      <template v-if="over"><span class="hint">{{ deny ? "不能放进分组" : "松开放进这里" }}</span></template>
      <template v-else-if="!dragging">
        <span v-if="conflicts" class="tag conf">{{ conflicts }} 个冲突</span>
        <span v-if="commitable" class="lnk wide" role="button" @click.stop="emit('commit')">提交这组</span>
        <Btn variant="ghost" size="xs" icon title="分组操作" aria-haspopup="menu" @click.stop="emit('menu', ($event.currentTarget as HTMLElement))"><Ellipsis /></Btn>
      </template>
    </div>
    <div :class="['clg-b', { fold: folded && !editing }]">
      <div>
        <div v-if="stashed" class="clg-stashed">
          <Package class="ic" /><span>{{ stashed.n }} 个文件已贮藏（{{ stashed.when }}）</span>
          <button type="button" class="lnk" @click="emit('openStash', stashed.id)">取回</button>
        </div>
        <slot />
        <div v-if="!shown && !stashed && !isNew" class="clg-empty">把文件拖到这里，或在文件上右键选「移到分组」<small>空分组只记在 OpenSvn 里，放进文件后才写入 svn</small></div>
      </div>
    </div>
  </div>
</template>
