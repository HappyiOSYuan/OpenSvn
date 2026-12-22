<script setup lang="ts">
import { t, listText } from "../../i18n";
import { Bug, HardDrive, KeyRound, TriangleAlert, Upload } from "lucide-vue-next";
import { computed } from "vue";
import type { PcFinding } from "../../stores/commit";
import { formatSize } from "../../utils/format";
import { splitPath } from "../../utils/wc";
import Btn from "../ui/Btn.vue";
import PrecommitModal from "./PrecommitModal.vue";

const props = defineProps<{
  open: boolean;
  /** Reminders still open. */
  findings: PcFinding[];
  fileCount: number;
  branch: string;
  narrow: boolean;
  /** Paths of the files to commit that are new (for "新增文件"). */
  addedFiles: string[];
}>();
const emit = defineEmits<{ back: []; confirm: [] }>();

interface Row {
  key: string;
  kind: "secret" | "debug" | "large";
  file: string;
  sub: string;
  mono: boolean;
}

const base = (p: string) => splitPath(p).name;
const lineHead = (f: PcFinding) => `${f.line != null ? t("第 {line} 行：", { line: f.line }) : ""}${(f.excerpt ?? "").trim()}`;
/** Only what is written into the repository; several debug lines in one file become one row. */
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const debugRows = new Map<string, { row: Row; hits: PcFinding[] }>();
  for (const f of props.findings) {
    if (f.kind === "unadded") continue;
    if (f.kind === "debug") {
      let g = debugRows.get(f.file);
      if (!g) {
        g = { row: { key: `d${f.file}`, kind: "debug", file: base(f.file), sub: "", mono: true }, hits: [] };
        debugRows.set(f.file, g);
        out.push(g.row);
      }
      g.hits.push(f);
      const lines = g.hits.map((h) => h.line).filter((n): n is number => n != null);
      g.row.sub = g.hits.length === 1 ? lineHead(f) : g.hits.length > 2 ? t("共 {n} 处调试代码（第 {lines} 行等）", { n: g.hits.length, lines: listText(lines.slice(0, 2).map(String)) }) : t("共 {n} 处调试代码（第 {lines} 行）", { n: g.hits.length, lines: listText(lines.slice(0, 2).map(String)) });
    } else if (f.kind === "large") {
      const isNew = props.addedFiles.includes(f.file);
      out.push({ key: `l${f.id}`, kind: "large", file: f.file, sub: isNew ? t("新增文件，大小 {size}", { size: formatSize(f.size ?? 0) }) : t("大小 {size}", { size: formatSize(f.size ?? 0) }), mono: false });
    } else {
      out.push({ key: `s${f.id}`, kind: "secret", file: base(f.file), sub: lineHead(f), mono: true });
    }
  }
  return out;
});

const note = computed(() => {
  const unadded = props.findings.filter((f) => f.kind === "unadded").map((f) => base(f.file));
  const risky = new Set(props.findings.filter((f) => f.kind !== "unadded").map((f) => f.file));
  const clean = Math.max(0, props.fileCount - risky.size);
  const first = unadded.length ? t("同目录未加入的 {files} 不会随本次提交上传", { files: listText(unadded) }) : "";
  const second = clean > 0 ? t("其余 {clean} 个已选文件未发现提醒", { clean }) : "";
  return first && second ? t("{first}；{second}。", { first, second }) : first || second ? t("{only}。", { only: first || second }) : "";
});
</script>

<template>
  <PrecommitModal :open="open" :title="t('确认仍要提交 {fileCount} 个文件到 {branch}', { fileCount, branch })" :sub="t('提交后将直接写入仓库历史，以下文件仍带未处理提醒')" tone="err" :width="520" :narrow="narrow" @close="emit('back')">
    <template #icon><TriangleAlert class="ic" /></template>
    <div class="pk-clist">
      <div v-for="r in rows" :key="r.key" class="pk-crow">
        <span :class="['pk-tag', r.kind === 'secret' ? 'err' : 'warn']">
          <KeyRound v-if="r.kind === 'secret'" class="ic" /><Bug v-else-if="r.kind === 'debug'" class="ic" /><HardDrive v-else class="ic" />{{ r.kind === "secret" ? t("疑似密钥") : r.kind === "debug" ? t("调试代码") : t("大文件") }}
        </span>
        <div class="pk-cmain">
          <span :class="['pk-cfile trunc', { mono: r.mono }]" :title="r.file">{{ r.file }}</span>
          <span :class="['pk-csub trunc', { mono: r.kind !== 'large' }]" :title="r.sub">{{ r.sub }}</span>
        </div>
      </div>
    </div>
    <div v-if="note" class="pk-note">{{ note }}</div>
    <template #footer>
      <span class="pk-meta">{{ t('目标分支：{branch}', { branch }) }}</span>
      <div class="pk-acts">
        <Btn data-autofocus @click="emit('back')">{{ t('返回审阅清单') }}</Btn>
        <Btn variant="danger" @click="emit('confirm')"><Upload class="ic sm inv" />{{ t('确认提交') }}</Btn>
      </div>
    </template>
  </PrecommitModal>
</template>
