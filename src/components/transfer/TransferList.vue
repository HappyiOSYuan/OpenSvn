<script setup lang="ts">
import { t } from "../../i18n";
import { Binary, Check, CircleCheck, CircleX, Files, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { useTransferStore, isActive, type XfRow, type XfSession } from "../../stores/transfer";
import { fmtBytes } from "../../utils/transfer";

/**
 * The file list of a transfer, rows of 34px, only the visible ones plus six above and below are
 * drawn. While the transfer runs the list follows the file on the wire; wheel and dragging the
 * scrollbar stop that (scrolling by the program does not).
 */
const props = defineProps<{
  session: XfSession;
  filter: "all" | "done" | "rest" | "bad";
  /** Skeleton rows while svn still compares (update, before the plan). */
  skeleton?: boolean;
}>();
const follow = defineModel<boolean>("follow", { required: true });
const emit = defineEmits<{ dir: [("up" | "down" | "in")] }>();

const tf = useTransferStore();
const ROW = 34;
const el = ref<HTMLElement | null>(null);
const top = ref(0);
const height = ref(400);

const ids = computed<XfRow[]>(() => {
  void tf.tick;
  const rows = props.session.rows;
  const f = props.filter;
  if (f === "all") return rows;
  return rows.filter((r) => {
    if (f === "done") return r.st === "done" || r.st === "conf";
    if (f === "rest") return r.st === "wait" || r.st === "run" || r.st === "skip";
    return r.st === "conf" || r.st === "fail";
  });
});
const slice = computed(() => {
  void tf.tick;
  const list = ids.value;
  const a = Math.max(0, Math.floor(top.value / ROW) - 6);
  const b = Math.min(list.length, Math.ceil((top.value + height.value) / ROW) + 6);
  const out: { r: XfRow; y: number; key: string }[] = [];
  for (let k = a; k < b; k++) out.push({ r: list[k], y: k * ROW + 4, key: list[k].path });
  return out;
});
const total = computed(() => ids.value.length * ROW + 8);
const running = computed(() => isActive(props.session));
const sized = computed(() => props.session.bytesTotal !== null);
const emptyText = computed(() => (props.filter === "bad" ? t("没有问题") : props.filter === "done" ? t("还没有完成的文件") : t("都传完了")));

function curIndex(): number {
  const list = ids.value;
  const run = list.findIndex((r) => r.st === "run");
  return run >= 0 ? run : -1;
}

let programmatic = false;
function followNow(jump: boolean) {
  const node = el.value;
  if (!node) return;
  const k = curIndex();
  if (k < 0) return;
  const y = k * ROW;
  const h = node.clientHeight;
  // The current row stays between 30% and 70% of the view; only outside that the list scrolls (to 40%).
  if (jump || y < node.scrollTop + h * 0.3 || y > node.scrollTop + h * 0.7) {
    programmatic = true;
    node.scrollTop = Math.max(0, y - h * 0.4);
    top.value = node.scrollTop;
    requestAnimationFrame(() => (programmatic = false));
  }
}
function onScroll() {
  if (!el.value) return;
  top.value = el.value.scrollTop;
  report();
}
function report() {
  const k = curIndex();
  if (k < 0 || !el.value) return emit("dir", "in");
  const y = k * ROW;
  emit("dir", y + ROW < top.value ? "up" : y > top.value + height.value ? "down" : "in");
}
function stopFollow() {
  if (!programmatic && follow.value && running.value) follow.value = false;
}
function measure() {
  if (el.value) height.value = el.value.clientHeight;
}

watch(
  () => tf.tick,
  async () => {
    if (follow.value && running.value) {
      await nextTick();
      followNow(false);
    }
    report();
  },
);
watch(
  () => [follow.value, props.filter] as const,
  async ([f]) => {
    await nextTick();
    if (f) followNow(true);
    else report();
  },
);
onMounted(() => {
  measure();
  if (typeof ResizeObserver !== "undefined" && el.value) new ResizeObserver(measure).observe(el.value);
  if (follow.value && running.value) followNow(true);
  report();
});

const dirShown = (r: XfRow) => r.dir || t("根目录");
const sizeText = (r: XfRow) => (r.act === "D" ? t("删除", { ctx: "status" }) : sized.value && r.size !== null ? fmtBytes(r.size) : "");
</script>

<template>
  <div ref="el" class="xf-list" @scroll.passive="onScroll" @wheel.passive="stopFollow" @pointerdown="stopFollow">
    <div v-if="skeleton" class="xf-sz" :style="{ height: 6 * ROW + 'px' }">
      <div v-for="k in 6" :key="k" class="xf-skel" :style="{ top: (k - 1) * ROW + 4 + 'px' }">
        <i /><i :style="{ width: 120 + (((k - 1) * 37) % 90) + 'px' }" /><i :style="{ width: 90 + (((k - 1) * 53) % 120) + 'px', opacity: 0.6 }" />
      </div>
    </div>
    <div v-else-if="!ids.length" class="xf-empty">
      <div><CircleCheck v-if="filter === 'bad'" /><Files v-else /><span>{{ emptyText }}</span></div>
    </div>
    <div v-else class="xf-sz" :style="{ height: total + 'px' }">
      <div v-for="o in slice" :key="o.key" :class="['xf-tr', o.r.st, { flash: o.r.st === 'done' && o.r.doneAt && tf.now - o.r.doneAt < 400 }]" :style="{ top: o.y + 'px' }" :title="o.r.dir ? o.r.dir + '/' + o.r.name : o.r.name">
        <span :class="['xf-tag', o.r.act]">{{ o.r.act }}</span><span class="nm">{{ o.r.name }}</span><Binary v-if="o.r.bin" class="bin" />
        <span class="dir">{{ dirShown(o.r) }}</span><span class="sz">{{ sizeText(o.r) }}</span>
        <span class="st">
          <template v-if="o.r.st === 'wait'"><span class="w" />{{ t('等待') }}</template>
          <template v-else-if="o.r.st === 'skip'">{{ t('没更新') }}</template>
          <template v-else-if="o.r.st === 'run'">{{ o.r.size ? Math.floor(o.r.p * 100) + "%" : session.op === "commit" ? t("上传中") : t("写入中") }}</template>
          <Check v-else-if="o.r.st === 'done'" />
          <template v-else-if="o.r.st === 'conf'"><TriangleAlert />{{ t('冲突') }}</template>
          <template v-else><CircleX />{{ t('失败') }}</template>
        </span>
        <span v-if="o.r.st === 'run'" :class="['lp', { ind: !o.r.size }]" :style="{ '--p': o.r.p.toFixed(3) }"><i /></span>
      </div>
    </div>
  </div>
</template>
