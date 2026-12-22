<script setup lang="ts">
import { t } from "../../i18n";
import { Check, Layers, LayersPlus, Search, TriangleAlert, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { MAX_NAME, skipText, useClStore } from "../../stores/changelist";
import { usePodStore } from "../../stores/pod";

/**
 * 「移到分组…」选择器（handoff 3）：拖动的键盘替代。打开即聚焦搜索框，直接打字筛选或输入新分组的名称；
 * ↑ ↓ 选择，Enter 移入（没有匹配时 = 新建并放入），Esc 关闭。
 */
const props = defineProps<{ open: boolean; ids: string[]; x: number; y: number }>();
const emit = defineEmits<{ close: []; done: [] }>();
const cl = useClStore();
const pod = usePodStore();

const q = ref("");
const hi = ref(0);
const root = ref<HTMLElement | null>(null);
const input = ref<HTMLInputElement | null>(null);
const pos = ref({ x: 0, y: 0 });
let counted = false;

const okIds = computed(() => props.ids.filter((id) => !cl.whyNot(id)));
const why = computed(() => props.ids.map((id) => cl.whyNot(id)).filter((w): w is NonNullable<typeof w> => !!w));
const inGroup = computed(() => okIds.value.some((id) => cl.groupOf(id)));
const trimmed = computed(() => q.value.trim());
const groups = computed(() => cl.names.filter((n) => !trimmed.value || n.includes(trimmed.value)));
const exact = computed(() => cl.names.includes(trimmed.value));

interface Entry {
  kind: "group" | "new" | "out";
  name?: string;
  disabled: boolean;
}
const entries = computed<Entry[]>(() => {
  const out: Entry[] = groups.value.map((name) => ({ kind: "group", name, disabled: !okIds.value.length }));
  out.push({ kind: "new", disabled: !okIds.value.length || exact.value });
  if (inGroup.value) out.push({ kind: "out", disabled: false });
  return out;
});
const enabled = computed(() => entries.value.map((e, i) => (e.disabled ? -1 : i)).filter((i) => i >= 0));
const count = (name: string) => cl.filesOf(name).length;
const allIn = (name: string) => okIds.value.length > 0 && okIds.value.every((id) => cl.groupOf(id) === name);

watch(q, () => {
  // 没有匹配的分组时，高亮落在「新建分组「…」」上
  const firstGroup = entries.value.findIndex((e) => e.kind === "group" && !e.disabled);
  hi.value = trimmed.value && !groups.value.length ? entries.value.findIndex((e) => e.kind === "new") : Math.max(0, firstGroup);
});

watch(
  () => props.open,
  async (o) => {
    if (o) {
      q.value = "";
      hi.value = 0;
      pos.value = { x: props.x, y: props.y };
      if (!counted) {
        counted = true;
        pod.pushOverlay();
      }
      document.addEventListener("mousedown", onDown, true);
      window.addEventListener("blur", close);
      await nextTick();
      const el = root.value;
      if (el) {
        const r = el.getBoundingClientRect();
        pos.value = { x: Math.max(8, Math.min(props.x, window.innerWidth - r.width - 8)), y: Math.max(8, Math.min(props.y, window.innerHeight - r.height - 8)) };
      }
      input.value?.focus();
    } else {
      document.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("blur", close);
      if (counted) {
        counted = false;
        pod.popOverlay();
      }
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDown, true);
  window.removeEventListener("blur", close);
  if (counted) pod.popOverlay();
});

function onDown(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) close();
}
function close() {
  emit("close");
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    close();
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const list = enabled.value;
    if (!list.length) return;
    const i = list.indexOf(hi.value);
    hi.value = list[(i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length];
  } else if (e.key === "Enter") {
    e.preventDefault();
    const e2 = entries.value[hi.value] && !entries.value[hi.value].disabled ? entries.value[hi.value] : entries.value[enabled.value[0]];
    if (e2) void pick(e2);
  }
}

async function pick(e: Entry) {
  if (e.disabled) return;
  const files = okIds.value;
  if (e.kind === "new" && !trimmed.value) {
    // 「新建分组…」：在分组视图里让标题行变输入框；按状态视图里就在这个框里输入名称
    if (cl.view === "group") {
      emit("done");
      cl.startNew(files, props.ids.length - files.length);
    } else input.value?.focus();
    return;
  }
  emit("done");
  if (e.kind === "group") await cl.moveTo(e.name!, files);
  else if (e.kind === "out") await cl.moveTo(null, files);
  else {
    const bad = cl.nameError(trimmed.value, null);
    if (bad) await cl.moveTo(trimmed.value, files);
    else await cl.createWith(trimmed.value, files);
  }
}
</script>

<template>
  <Teleport to="body">
    <Transition name="pop">
      <div v-if="open" ref="root" class="menu-pop ctx-menu pk-pop" role="dialog" :aria-label="t('移到分组')" :style="{ left: pos.x + 'px', top: pos.y + 'px' }" @contextmenu.prevent>
        <label class="field-in">
          <Search class="ic sm" aria-hidden="true" />
          <input ref="input" v-model="q" type="text" :placeholder="t('筛选，或输入新分组的名称')" :aria-label="t('筛选，或输入新分组的名称')" :maxlength="MAX_NAME" @keydown="onKey" />
          <button v-if="q" type="button" class="ws-clr" :aria-label="t('清除')" @click="q = ''; input?.focus()"><X class="ic xs" /></button>
        </label>
        <div class="m-h">{{ ids.length > 1 ? t("移到分组（{n} 个文件）", { n: ids.length }) : t("移到分组") }}</div>
        <template v-for="(en, i) in entries" :key="en.kind + (en.name ?? '')">
          <template v-if="en.kind === 'group'">
            <button type="button" :class="['side-menu-item', { hi: hi === i }]" :disabled="en.disabled" @mouseenter="hi = i" @click="pick(en)">
              <Layers class="ic" /><span class="m-t"><span>{{ en.name }}</span></span><span class="m-n">{{ count(en.name!) }}</span>
              <Check v-if="allIn(en.name!)" class="ic ck" />
            </button>
          </template>
          <template v-else-if="en.kind === 'new'">
            <div v-if="trimmed && !groups.length" class="pk-none">{{ t('没有叫「{trimmed}」的分组', { trimmed }) }}</div>
            <div class="m-sep" />
            <button type="button" :class="['side-menu-item', { hi: hi === i }]" :disabled="en.disabled" @mouseenter="hi = i" @click="pick(en)">
              <LayersPlus class="ic" /><span class="m-t"><span>{{ trimmed && !exact ? t("新建分组「{trimmed}」", { trimmed }) : t("新建分组…") }}</span></span>
            </button>
          </template>
          <button v-else type="button" :class="['side-menu-item', { hi: hi === i }]" @mouseenter="hi = i" @click="pick(en)">
            <X class="ic" /><span class="m-t"><span>{{ t('移出分组') }}</span><span class="m-s">{{ t('文件回到未分组，内容不变') }}</span></span>
          </button>
        </template>
        <div v-if="why.length" class="cl-pk-note">
          <TriangleAlert class="ic" />
          <span>{{ okIds.length ? t("会跳过 {list}：svn 的分组只能放已加入版本控制的文件，一个文件只能在一个分组里。", { list: skipText(why) }) : t("{list}不能放进分组：svn 的分组只能放已加入版本控制的文件，一个文件只能在一个分组里。", { list: skipText(why) }) }}</span>
        </div>
        <div class="pk-foot"><span><kbd>↑</kbd> <kbd>↓</kbd> {{ t('选择', { ctx: 'kbd' }) }}</span><span><kbd>Enter</kbd> {{ t('移入', { ctx: 'kbd' }) }}</span><span><kbd>Esc</kbd> {{ t('关闭') }}</span></div>
      </div>
    </Transition>
  </Teleport>
</template>
