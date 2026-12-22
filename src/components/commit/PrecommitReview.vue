<script setup lang="ts">
import { t, listText, clauses } from "../../i18n";
import { Bug, ChevronRight, FileUp, HardDrive, KeyRound, Plus, ShieldAlert } from "lucide-vue-next";
import { computed, nextTick, ref } from "vue";
import type { PcFinding } from "../../stores/commit";
import { formatSize } from "../../utils/format";
import { splitPath } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import PrecommitModal from "./PrecommitModal.vue";

const props = defineProps<{
  open: boolean;
  /** Reminders still open. */
  findings: PcFinding[];
  /** At least one reminder was handled in this layer: "还有 M 处提醒". */
  handled: boolean;
  groupOpen: Record<string, boolean>;
  narrow: boolean;
  /** Files that will be committed (the number on the main button). */
  fileCount: number;
  /** "修改 4，新增 2" part of the footer, without the branch. */
  scope: string;
  branch: string;
  /** Finding ids whose action is running. */
  busy: number[];
}>();
const emit = defineEmits<{
  close: [];
  locate: [f: PcFinding];
  uncheck: [f: PcFinding];
  add: [f: PcFinding];
  force: [];
  toggle: [key: string];
}>();

const modal = ref<InstanceType<typeof PrecommitModal> | null>(null);

type Entry =
  | { type: "single"; f: PcFinding; key: string }
  | { type: "group"; kind: "secret" | "debug"; file: string; items: PcFinding[]; key: string };

/** Same file + same rule with two or more hits becomes one group card, placed where its first hit is. */
const entries = computed<Entry[]>(() => {
  const out: Entry[] = [];
  const groups = new Map<string, Extract<Entry, { type: "group" }>>();
  const counts = new Map<string, number>();
  for (const f of props.findings) {
    if (f.kind === "secret" || f.kind === "debug") counts.set(`${f.kind}\0${f.file}`, (counts.get(`${f.kind}\0${f.file}`) ?? 0) + 1);
  }
  for (const f of props.findings) {
    if (f.kind === "secret" || f.kind === "debug") {
      const k = `${f.kind}\0${f.file}`;
      if ((counts.get(k) ?? 0) >= 2) {
        let g = groups.get(k);
        if (!g) {
          g = { type: "group", kind: f.kind, file: f.file, items: [], key: k };
          groups.set(k, g);
          out.push(g);
        }
        g.items.push(f);
        continue;
      }
    }
    out.push({ type: "single", f, key: `f${f.id}` });
  }
  for (const g of groups.values()) g.items.sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
  return out;
});

const KIND_LABEL = { get secret() { return t("疑似密钥"); }, get debug() { return t("调试代码"); }, get large() { return t("大文件"); }, get unadded() { return t("可能漏加"); } } as const;
const title = computed(() => (props.handled ? t("提交前检查还有 {n} 处提醒", { n: props.findings.length }) : t("提交前检查发现 {n} 处提醒", { n: props.findings.length })));
const sub = computed(() => {
  const files = new Set(props.findings.map((f) => f.file));
  const merged = entries.value.some((e) => e.type === "group");
  if (merged && files.size >= 2) {
    const parts = (Object.keys(KIND_LABEL) as (keyof typeof KIND_LABEL)[])
      .map((k) => [k, props.findings.filter((f) => f.kind === k).length] as const)
      .filter(([, n]) => n > 0)
      .map(([k, n]) => `${KIND_LABEL[k]} ${n}`);
    return t("涉及 {files} 个文件（{kinds}），按风险排序，同文件多处已合并", { files: files.size, kinds: clauses(parts) });
  }
  return props.narrow ? t("本机规则扫描结果，仅作提醒，确认无误后仍可提交") : t("以下结果由本机规则扫描生成，仅作提醒，确认无误后仍可提交");
});
const meta = computed(() => (props.narrow ? t("{scope}，目标 {branch}", { scope: props.scope, branch: props.branch }) : t("{scope}，提交到 {branch}", { scope: props.scope, branch: props.branch })));
const metaText = computed(() => (props.branch ? meta.value : props.scope));

const base = (p: string) => splitPath(p).name;
const dirOf = (p: string) => splitPath(p).dir;
const lineText = (f: PcFinding) => (f.line != null ? t("第 {line} 行", { line: f.line }) : "");
const lineList = (items: PcFinding[]) => {
  const ls = items.map((i) => i.line).filter((n): n is number => n != null);
  return ls.length > 6 ? t("第 {lines} 行等 {n} 处", { lines: listText(ls.slice(0, 5).map(String)), n: ls.length }) : t("第 {lines} 行", { lines: listText(ls.map(String)) });
};
const trimCode = (s: string | null) => (s ?? "").trim();
const isBusy = (f: PcFinding) => props.busy.includes(f.id);
const desc = (f: PcFinding) =>
  f.kind === "secret" ? t("新增行疑似写死密钥") : f.kind === "debug" ? t("新增行包含调试输出") : f.kind === "large" ? t("单个新增文件超过 5 MB 提醒阈值") : "";

async function afterAction() {
  await nextTick();
  modal.value?.focusSafe();
}
function onUncheck(f: PcFinding) {
  emit("uncheck", f);
  void afterAction();
}
function onAdd(f: PcFinding) {
  emit("add", f);
  void afterAction();
}
</script>

<template>
  <PrecommitModal ref="modal" :open="open" :title="title" :sub="sub" tone="warn" :width="narrow ? 520 : 560" :body-max="narrow ? 316 : 448" :narrow="narrow" closable @close="emit('close')">
    <template #icon><ShieldAlert class="ic" /></template>

    <TransitionGroup name="pk-card" tag="div" class="pk-list">
      <template v-for="(e, ei) in entries" :key="'t' + e.key">
        <!-- same file, several hits -->
        <div v-if="e.type === 'group'" :key="e.key" :class="['pk-card grouped', { err: e.kind === 'secret', collapsed: !groupOpen[e.key] }]" :style="{ '--i': ei }">
          <component :is="e.kind === 'secret' ? 'div' : 'button'" :type="e.kind === 'secret' ? undefined : 'button'" class="pk-gh" :aria-expanded="e.kind === 'secret' ? undefined : !!groupOpen[e.key]" @click="e.kind !== 'secret' && emit('toggle', e.key)">
            <ChevronRight v-if="e.kind !== 'secret'" :class="['ic sm pk-chev', { open: groupOpen[e.key] }]" />
            <span :class="['pk-tag', e.kind === 'secret' ? 'err' : 'warn']">
              <KeyRound v-if="e.kind === 'secret'" class="ic" /><Bug v-else class="ic" />{{ KIND_LABEL[e.kind] }}
            </span>
            <span class="pk-file mono">{{ base(e.file) }}</span>
            <span class="pk-dir mono trunc">{{ dirOf(e.file) }}</span>
            <span class="grow" />
            <span class="pk-cnt">{{ t('{n} 处', { n: e.items.length }) }}</span>
          </component>
          <div :class="['pk-fold', { open: e.kind === 'secret' || groupOpen[e.key] }]" :inert="e.kind !== 'secret' && !groupOpen[e.key]">
            <div class="pk-fold-in">
              <div class="pk-hits">
                <div v-for="h in e.items" :key="h.id" class="pk-hit">
                  <span class="pk-ln">{{ lineText(h) }}</span>
                  <span :class="['pk-code trunc', { err: h.kind === 'secret' }]" :title="trimCode(h.excerpt)">{{ trimCode(h.excerpt) }}</span>
                  <button type="button" class="pk-link" @click="emit('locate', h)">{{ t('查看位置') }}</button>
                </div>
              </div>
            </div>
          </div>
          <div v-if="e.kind !== 'secret' && !groupOpen[e.key]" class="pk-lines">{{ t('{n}（点击展开逐行定位）', { n: lineList(e.items) }) }}</div>
        </div>

        <!-- one reminder -->
        <div v-else :key="e.key" :class="['pk-card', { err: e.f.kind === 'secret' }]" :style="{ '--i': ei }">
          <div class="pk-top">
            <span :class="['pk-tag', e.f.kind === 'secret' ? 'err' : e.f.kind === 'unadded' ? 'info' : 'warn']">
              <KeyRound v-if="e.f.kind === 'secret'" class="ic" /><Bug v-else-if="e.f.kind === 'debug'" class="ic" /><HardDrive v-else-if="e.f.kind === 'large'" class="ic" /><FileUp v-else class="ic" />{{ KIND_LABEL[e.f.kind] }}
            </span>
            <span :class="['pk-file trunc', { mono: e.f.kind !== 'large' }]" :title="e.f.file">{{ e.f.kind === "large" ? e.f.file : base(e.f.file) }}</span>
            <span v-if="e.f.kind === 'secret' || e.f.kind === 'debug'" class="pk-loc">{{ lineText(e.f) }}</span>
            <span v-else-if="e.f.kind === 'large'" class="pk-loc mono">{{ formatSize(e.f.size ?? 0) }}</span>
            <span v-else class="pk-loc">{{ t('同目录未加入') }}</span>
            <span class="grow" />
            <button v-if="e.f.kind === 'secret' || e.f.kind === 'debug'" type="button" class="pk-link" @click="emit('locate', e.f)">{{ t('查看位置') }}</button>
            <Btn v-else-if="e.f.kind === 'large'" size="xs" :disabled="isBusy(e.f)" @click="onUncheck(e.f)">{{ t('取消勾选') }}</Btn>
            <Btn v-else size="xs" :disabled="isBusy(e.f)" @click="onAdd(e.f)"><Plus class="ic xs" />{{ t('加入') }}</Btn>
          </div>
          <div class="pk-bot">
            <template v-if="e.f.kind === 'secret' || e.f.kind === 'debug'">
              <span :class="['pk-code trunc', { err: e.f.kind === 'secret' }]" :title="trimCode(e.f.excerpt)">{{ trimCode(e.f.excerpt) }}</span>
              <span class="pk-desc">{{ desc(e.f) }}</span>
            </template>
            <span v-else-if="e.f.kind === 'large'" class="pk-desc">{{ desc(e.f) }}</span>
            <span v-else class="pk-desc mono trunc">{{ t('与 {name} 同在 {dir}', { name: base(e.f.sibling ?? ""), dir: dirOf(e.f.file) || t("工作副本根目录") }) }}</span>
          </div>
        </div>
      </template>
    </TransitionGroup>

    <template #footer>
      <span class="pk-meta trunc">{{ metaText }}</span>
      <div class="pk-acts">
        <Btn data-autofocus @click="emit('close')">{{ t('返回修改') }}</Btn>
        <Btn variant="warn-o" :disabled="fileCount === 0" @click="emit('force')">{{ t('仍要提交 {fileCount} 个文件', { fileCount }) }}</Btn>
      </div>
    </template>
  </PrecommitModal>
</template>
