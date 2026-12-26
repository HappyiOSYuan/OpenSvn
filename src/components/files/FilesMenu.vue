<script setup lang="ts">
import { Check, ChevronRight } from "lucide-vue-next";
import { nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from "vue";
import { getLang } from "../../i18n";
import { usePodStore } from "../../stores/pod";

export interface FMenuItem {
  label?: string;
  sub?: string;
  icon?: Component;
  danger?: boolean;
  disabled?: boolean;
  /** Shown beside the label (shortcut). */
  kb?: string;
  /** Reason shown on hover when disabled. */
  why?: string;
  /** A separator line. */
  sep?: boolean;
  /** A heading row (mono path, or `ui` for a normal-font title). */
  head?: string;
  ui?: boolean;
  children?: FMenuItem[];
  /** Check mark menus (the column menu): the menu stays open on click. */
  check?: boolean;
  checked?: boolean;
  /** Right-aligned small text. */
  hint?: string;
  run?: () => void;
}

const props = defineProps<{ x: number; y: number; items: FMenuItem[] }>();
const emit = defineEmits<{ close: [] }>();

const pod = usePodStore();
const root = ref<HTMLElement | null>(null);
const pos = ref({ x: props.x, y: props.y });
const subAt = ref<{ index: number; x: number; y: number } | null>(null);
const subEl = ref<HTMLElement | null>(null);
const subPos = ref({ x: 0, y: 0 });
const hot = ref(-1);
// Check marks flip at once without closing the menu.
const flips = ref<Record<number, boolean>>({});

const selectable = (i: FMenuItem) => !i.sep && !i.head && !i.disabled;

function place() {
  const el = root.value;
  if (!el) return;
  const r = el.getBoundingClientRect();
  pos.value = {
    x: Math.max(8, Math.min(props.x, window.innerWidth - r.width - 8)),
    y: Math.max(8, Math.min(props.y, window.innerHeight - r.height - 8)),
  };
}

function onDoc(e: MouseEvent) {
  const t = e.target as Node;
  if (root.value?.contains(t) || subEl.value?.contains(t)) return;
  emit("close");
}
function onKey(e: KeyboardEvent) {
  const list = props.items;
  if (e.key === "Escape") {
    e.stopPropagation();
    if (subAt.value) subAt.value = null;
    else emit("close");
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const dir = e.key === "ArrowDown" ? 1 : -1;
    let i = hot.value;
    for (let n = 0; n < list.length; n++) {
      i = (i + dir + list.length) % list.length;
      if (selectable(list[i])) break;
    }
    hot.value = i;
  } else if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") {
    const it = list[hot.value];
    if (!it || !selectable(it)) return;
    e.preventDefault();
    if (it.children) void openSub(hot.value);
    else if (e.key !== "ArrowRight") click(it, hot.value);
  } else if (e.key === "ArrowLeft") {
    subAt.value = null;
  }
}
onMounted(async () => {
  pod.pushOverlay();
  document.addEventListener("mousedown", onDoc, true);
  document.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", onBlur);
  await nextTick();
  place();
});
const onBlur = () => emit("close");
onBeforeUnmount(() => {
  pod.popOverlay();
  document.removeEventListener("mousedown", onDoc, true);
  document.removeEventListener("keydown", onKey, true);
  window.removeEventListener("blur", onBlur);
});

// The texts change length with the language: place the menu again from its anchor, and the open submenu from its row.
watch(
  () => getLang(),
  async () => {
    await nextTick();
    place();
    const open = subAt.value;
    if (!open) return;
    await nextTick();
    const row = root.value?.querySelector<HTMLElement>(`.mi[data-idx="${open.index}"]`);
    if (row) placeSub(row.getBoundingClientRect());
  },
);

function placeSub(r: DOMRect) {
  const el = subEl.value;
  if (!el) return;
  const s = el.getBoundingClientRect();
  let x = r.right - 4;
  if (x + s.width > window.innerWidth - 8) x = Math.max(8, r.left - s.width + 4);
  subPos.value = { x, y: Math.max(8, Math.min(r.top - 6, window.innerHeight - s.height - 8)) };
}

async function openSub(i: number, ev?: Event) {
  const rowEl = (ev?.currentTarget as HTMLElement | undefined) ?? root.value?.querySelector<HTMLElement>(`.mi[data-idx="${i}"]`);
  const r = rowEl?.getBoundingClientRect();
  if (!r) return;
  subAt.value = { index: i, x: r.right - 4, y: r.top - 6 };
  subPos.value = { x: r.right - 4, y: r.top - 6 };
  await nextTick();
  placeSub(r);
}

function click(it: FMenuItem, i: number) {
  if (!selectable(it)) return;
  if (it.children) return;
  if (it.check) {
    flips.value[i] = !(flips.value[i] ?? it.checked);
    it.run?.();
    return;
  }
  emit("close");
  it.run?.();
}
const isChecked = (it: FMenuItem, i: number) => flips.value[i] ?? !!it.checked;
</script>

<template>
  <Teleport to="body">
    <div ref="root" class="fmenu" role="menu" :style="{ left: pos.x + 'px', top: pos.y + 'px' }" @contextmenu.prevent>
      <template v-for="(it, i) in items" :key="i">
        <div v-if="it.sep" class="msep" role="separator" />
        <div v-else-if="it.head" :class="['mh', { ui: it.ui }]" :title="it.head">{{ it.head }}</div>
        <button
          v-else
          type="button"
          :class="['mi', { red: it.danger, hot: hot === i || subAt?.index === i }]"
          role="menuitem"
          :data-idx="i"
          :disabled="it.disabled"
          :title="it.disabled ? it.why : undefined"
          @mouseenter="hot = i; it.children && !it.disabled ? openSub(i, $event) : (subAt = null)"
          @click="it.children ? openSub(i, $event) : click(it, i)"
        >
          <span v-if="it.check" :class="['cb', { on: isChecked(it, i) }]"><Check v-if="isChecked(it, i)" class="ic" /></span>
          <component :is="it.icon" v-else-if="it.icon" class="ic" />
          <span class="m2">{{ it.label }}<small v-if="it.sub">{{ it.sub }}</small></span>
          <span v-if="it.hint" class="hint">{{ it.hint }}</span>
          <span v-if="it.kb" class="kb">{{ it.kb }}</span>
          <ChevronRight v-if="it.children" class="ic sub-ar" />
        </button>
      </template>
    </div>
    <div v-if="subAt && items[subAt.index]?.children" ref="subEl" class="fmenu sub" role="menu" :style="{ left: subPos.x + 'px', top: subPos.y + 'px' }" @contextmenu.prevent>
      <template v-for="(c, j) in items[subAt.index].children" :key="j">
        <div v-if="c.sep" class="msep" role="separator" />
        <div v-else-if="c.head" :class="['mh', { ui: c.ui }]">{{ c.head }}</div>
        <button v-else type="button" :class="['mi', { red: c.danger }]" role="menuitem" :disabled="c.disabled" :title="c.disabled ? c.why : undefined" @click="emit('close'); c.run?.()">
          <component :is="c.icon" v-if="c.icon" class="ic" />
          <span class="m2">{{ c.label }}<small v-if="c.sub">{{ c.sub }}</small></span>
        </button>
      </template>
    </div>
  </Teleport>
</template>
