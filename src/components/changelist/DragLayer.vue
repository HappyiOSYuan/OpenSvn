<script setup lang="ts">
import { t } from "../../i18n";
import { Ban, Layers, LayersPlus } from "lucide-vue-next";
import { computed } from "vue";
import { skipText, useClStore, whyLine } from "../../stores/changelist";
import { badgeKind, categoryOf, splitPath } from "../../utils/wc";
import type { DragState } from "./useClDrag";

/** 拖动中跟着指针的小卡和结果小条（handoff 4）。 */
const props = defineProps<{ drag: DragState }>();
const cl = useClStore();

const BADGE: Record<string, [string, string]> = {
  conflict: ["C", "C"],
  prop: ["C", "C"],
  modified: ["M", "M"],
  added: ["A", "A"],
  untracked: ["U", "?"],
  missing: ["X", "!"],
  deleted: ["D", "D"],
};
const first = computed(() => cl.items.find((s) => s.path === props.drag.ids[0]));
const badge = computed(() => (first.value && categoryOf(first.value) ? BADGE[badgeKind(first.value)] : ["M", "M"]));
const label = computed(() => {
  const name = splitPath(props.drag.ids[0]).name;
  return props.drag.ids.length > 1 ? t("{name} 等 {n} 个文件", { name, n: props.drag.ids.length }) : name;
});
const why = computed(() => props.drag.ids.map((id) => cl.whyNot(id)).filter((w): w is NonNullable<typeof w> => !!w));
const bad = computed(() => why.value.length === props.drag.ids.length);
const some = computed(() => !bad.value && why.value.length > 0);

/** 指针下方小条的内容：能放 / 部分能放 / 全不能放。 */
const tip = computed<{ kind: "ok" | "no"; icon: "layers" | "new" | "ban"; text: string } | null>(() => {
  const over = props.drag.over;
  const skip = some.value ? t("，跳过 {n}", { n: skipText(why.value) }) : "";
  if (bad.value) {
    const dir = why.value.every((w) => w === "directory");
    const sub = props.drag.ids.length > 1 ? t("这些文件") : dir ? t("目录") : t("未跟踪文件");
    return { kind: "no", icon: "ban", text: t("{sub}不能放进分组：{n}", { sub, n: whyLine(why.value) }) };
  }
  if (over === "un") return { kind: "ok", icon: "layers", text: t("移出分组") };
  if (over === "new") return { kind: "ok", icon: "new", text: t("新建分组{skip}", { skip }) };
  if (over?.startsWith("g:")) return { kind: "ok", icon: "layers", text: t("放进「{n}」{skip}", { n: over.slice(2), skip }) };
  return some.value ? { kind: "no", icon: "ban", text: t("{n}会被跳过", { n: skipText(why.value) }) } : null;
});
const gx = computed(() => props.drag.x + 12);
const gy = computed(() => props.drag.y - 17);
</script>

<template>
  <Teleport to="body">
    <div :class="['drag-ghost', { multi: drag.ids.length > 1, bad, still: drag.moved }]" :style="{ left: gx + 'px', top: gy + 'px' }" aria-hidden="true">
      <span :class="['badge', badge[0]]">{{ badge[1] }}</span><span class="gt">{{ label }}</span>
      <span v-if="drag.ids.length > 1" class="n">{{ drag.ids.length }}</span>
    </div>
    <div v-if="tip && !drag.dropping" class="dg-tip" :style="{ left: gx + 4 + 'px', top: gy + 42 + 'px' }" aria-hidden="true">
      <span :class="tip.kind === 'ok' ? 'ok-i' : 'no-i'"><Ban v-if="tip.icon === 'ban'" class="ic" /><LayersPlus v-else-if="tip.icon === 'new'" class="ic" /><Layers v-else class="ic" /></span>{{ tip.text }}
    </div>
    <div class="sr-only" aria-live="polite">{{ tip?.text }}</div>
  </Teleport>
</template>
