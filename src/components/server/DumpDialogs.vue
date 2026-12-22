<script setup lang="ts">
import { T } from "../../i18n/T";
import { CircleAlert, CircleCheck, Copy, Download, FolderOpen, Square, TriangleAlert, Upload } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { appPath, openDialog, revealInFolder, savePath } from "../../api/bridge";
import { repoLoadCheck } from "../../api/server";
import { toCommandError } from "../../api/svn";
import type { FilePlace, LoadCheck } from "../../api/types";
import { platformName } from "../../platform";
import { useDumpStore } from "../../stores/dump";
import { useServerStore } from "../../stores/server";
import { copyText } from "../../utils/clipboard";
import { duration, jobPct, jobText } from "../../utils/dump";
import { formatBytes } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import ErrNote from "./ErrNote.vue";
import "../../styles/dump.css";
import { t } from "../../i18n";

/** 导出仓库、从导出文件导入新仓库。任务本身在 dump store 里，关掉窗口后继续。 */
const sv = useServerStore();
const dumps = useDumpStore();
const router = useRouter();
const d = computed(() => dumps.dlg);
const exporting = computed(() => d.value?.kind === "export");
const importing = computed(() => d.value?.kind === "import");
const job = computed(() => {
  const j = d.value?.repo ? dumps.jobOf(d.value.node, d.value.repo) : null;
  // A finished import that was never looked at must not show up as this repository's export.
  return j && j.op === (d.value!.kind === "export" ? "dump" : "load") ? j : null;
});
watch(() => sv.nodeId, () => dumps.close());
const finder = computed(() => (platformName.value === "windows" ? t("资源管理器") : t("访达")));

// ---------- export ----------
const target = ref<FilePlace>("local");
const localPath = ref("");
const serverPath = ref("");
/** The path came from the system's save dialog, which already asked about replacing. */
const picked = ref("");
const range = ref<"all" | "part">("all");
const from = ref("");
const to = ref("");
const deltas = ref(false);
const youngest = computed(() => sv.repos.find((r) => r.name === d.value?.repo)?.youngest ?? (sv.repoInfo?.name === d.value?.repo ? sv.repoInfo?.youngest : null) ?? 0);
const path = computed({
  get: () => (target.value === "server" ? serverPath.value : localPath.value),
  set: (v: string) => void (target.value === "server" ? (serverPath.value = v) : (localPath.value = v)),
});
const PLACES = [
  { value: "local" as const, get label() { return t("保存到这台电脑"); } },
  { value: "server" as const, get label() { return t("保存到远程服务器"); } },
];
const RANGES = computed(() => [
  { value: "all" as const, label: t("全部版本（r0 至 r{rev}）", { rev: youngest.value }) },
  { value: "part" as const, label: t("指定一段版本") },
]);
const rangeBad = computed(() => {
  if (range.value !== "part") return "";
  const a = from.value.trim();
  const b = to.value.trim();
  if (!/^\d+$/.test(a) || !/^\d+$/.test(b) || Number(a) > Number(b) || Number(b) > youngest.value) return t("请填 0 至 {rev} 之间的版本号，起始版本不能大于结束版本", { rev: youngest.value });
  return "";
});
const exportWhy = computed(() => rangeBad.value || (path.value.trim() ? "" : t("请填写保存位置")));
const exists = computed(() => exporting.value && job.value?.error?.kind === "duplicate_name");

async function pickTarget() {
  const p = await savePath({ defaultPath: localPath.value, title: t("导出到") });
  if (p) localPath.value = picked.value = p;
}
function startExport(overwrite = false) {
  const x = d.value;
  if (!x?.repo || exportWhy.value) return;
  const part = range.value === "part";
  const file = path.value.trim();
  dumps.startDump(
    x.node,
    { repo: x.repo, target: target.value, path: file, from: part ? Number(from.value) : null, to: part ? Number(to.value) : null, deltas: deltas.value, overwrite: overwrite || (target.value === "local" && file === picked.value) },
    part ? Number(to.value) : youngest.value,
  );
}
function renameAndStart() {
  const cur = path.value.trim();
  const m = cur.match(/^(.*?)(?:-(\d+))?(\.[^./\\]*)?$/)!;
  path.value = `${m[1]}-${Number(m[2] ?? 1) + 1}${m[3] ?? ""}`;
  startExport();
}
function retryExport() {
  const x = d.value;
  const p = job.value?.dump;
  if (x && p) dumps.startDump(x.node, p, job.value!.total);
}
const done = computed(() => (job.value && !job.value.running && !job.value.error ? job.value : null));
const failed = computed(() => (job.value && !job.value.running && job.value.error ? job.value : null));
const rangeText = computed(() => {
  const r = done.value?.result;
  return r ? t("r{from} 至 r{to}", { from: r.revision_from, to: r.revision_to }) : "";
});
const took = computed(() => (done.value?.mine && done.value.finished ? t("，耗时 {time}", { time: duration(done.value.finished - done.value.started) }) : ""));

// ---------- import ----------
const source = ref<FilePlace>("local");
const file = ref("");
const check = ref<LoadCheck | null>(null);
const checking = ref(false);
const checkErr = ref("");
const name = ref("");
const newUuid = ref(true);
const bypass = ref(false);
let seq = 0;
const SOURCES = [
  { value: "server" as const, get label() { return t("服务器上的文件"); } },
  { value: "local" as const, get label() { return t("这台电脑上的文件"); } },
];
const NAME_RE = /^[A-Za-z0-9._-]+$/;
const nameErr = computed(() => {
  const n = name.value.trim();
  if (!n) return "";
  if (!NAME_RE.test(n)) return t("名称只能用字母、数字、短横、下划线和点");
  if (n.startsWith(".")) return t("名称不能以点开头");
  if (sv.repos.some((r) => r.name.toLowerCase() === n.toLowerCase())) return t("已经有叫 {name} 的仓库", { name: n });
  return "";
});
const PROBLEM = {
  get not_dump() { return t("这不是 SVN 导出文件"); },
  get compressed() { return t("这是压缩文件，请先解压后再导入"); },
  get incremental() { return t("这是增量导出文件，不能用来新建仓库"); },
};
const fileWhy = computed(() => {
  if (!file.value.trim()) return t("请选择导出文件");
  if (checking.value) return t("正在检查文件");
  if (!check.value) return checkErr.value ? t("读不到这个文件") : t("请检查文件");
  return check.value.problem ? PROBLEM[check.value.problem] : "";
});
const importWhy = computed(() => fileWhy.value || nameErr.value || (name.value.trim() ? "" : t("请填写新仓库名称")));
function resetCheck() {
  seq++;
  check.value = null;
  checkErr.value = "";
  checking.value = false;
}
async function runCheck() {
  const x = d.value;
  const p = file.value.trim();
  if (!x || !p) return;
  resetCheck();
  const n = seq;
  checking.value = true;
  try {
    const r = await repoLoadCheck(x.node, source.value, p);
    if (n === seq) check.value = r;
  } catch (e) {
    if (n === seq) checkErr.value = toCommandError(e).message;
  }
  if (n === seq) checking.value = false;
}
function setSource(v: FilePlace) {
  source.value = v;
  file.value = "";
  resetCheck();
}
async function pickFile() {
  const p = await openDialog({ title: t("选择导出文件"), filters: [{ name: t("SVN 导出文件"), extensions: ["dump", "svndump", "*"] }] });
  if (typeof p !== "string") return;
  file.value = p;
  await runCheck();
}
function startImport(skip = false) {
  const x = d.value;
  if (!x) return;
  const old = job.value?.load;
  const params = old ?? { repo: name.value.trim(), source: source.value, path: file.value.trim(), newUuid: newUuid.value, bypassPropValidation: false };
  if (!old && importWhy.value) return;
  d.value!.repo = params.repo;
  dumps.startLoad(x.node, { ...params, bypassPropValidation: skip || params.bypassPropValidation }, old ? job.value!.totalBytes : (check.value?.bytes ?? 0));
  bypass.value = false;
}
function backToForm() {
  const x = d.value;
  if (x?.repo) dumps.drop(x.node, x.repo);
  if (x) x.repo = undefined;
  if (file.value) void runCheck();
}
const propError = computed(() => importing.value && failed.value?.error?.kind === "load_prop_invalid");
const loadedRev = computed(() => {
  const r = done.value?.result as { revision_to?: number; youngest?: number | null } | null | undefined;
  return r?.revision_to ?? r?.youngest ?? done.value?.revision ?? 0;
});
async function openRepo() {
  const x = d.value;
  if (!x?.repo) return;
  const repo = x.repo;
  dumps.close();
  await sv.refreshRepos();
  await router.push(`/server/${encodeURIComponent(x.node)}/repo/${encodeURIComponent(repo)}`);
}

watch(
  () => d.value && `${d.value.kind}:${d.value.node}`,
  async () => {
    const x = d.value;
    if (!x) return;
    bypass.value = false;
    if (x.kind === "export") {
      const p = x.repo ? dumps.jobOf(x.node, x.repo)?.dump : undefined;
      picked.value = "";
      target.value = p?.target ?? "local";
      range.value = p?.from != null ? "part" : "all";
      from.value = String(p?.from ?? 0);
      to.value = String(p?.to ?? youngest.value);
      deltas.value = p?.deltas ?? false;
      serverPath.value = p?.target === "server" ? p.path : `${sv.node?.backup_dir ?? ""}/${x.repo}.dump`;
      localPath.value = p?.target === "local" ? p.path : "";
      if (!localPath.value) {
        const dir = await appPath("downloads");
        if (d.value === x && !localPath.value) localPath.value = dir ? `${dir}/${x.repo}.dump` : "";
      }
    } else {
      source.value = sv.isRemote ? "server" : "local";
      file.value = "";
      name.value = "";
      newUuid.value = true;
      resetCheck();
    }
  },
  { immediate: true },
);
const close = () => dumps.close();
</script>

<template>
  <Dialog :open="exporting" :title="t('导出仓库 {name}', { name: d?.repo ?? '' })" :width="600" :icon="Download" @close="close">
    <template v-if="!job || exists">
      <div v-if="exists" class="note warn ds-note" role="alert"><TriangleAlert class="ic" /><span><b>{{ t("目标位置已经有同名文件") }}</b><div class="ds-path">{{ job!.path }}</div>{{ t("请改个名字，或明确覆盖它。") }}</span></div>
      <div class="ds-form">
        <div class="note warn ds-note"><CircleAlert class="ic" /><span><b>{{ t("导出文件不包含钩子、权限和用户设置") }}</b>{{ t("只有文件内容和提交历史。要保留完整环境，请用「备份」页。") }}</span></div>
        <div class="ds-group">
          <span class="label">{{ t("保存位置") }}</span>
          <Seg v-if="sv.isRemote" v-model="target" :options="PLACES" />
          <div class="ds-row">
            <input v-model="path" class="input mono" type="text" spellcheck="false" :aria-label="target === 'server' ? t('服务器上的文件路径') : t('保存到')" />
            <Btn v-if="target === 'local'" variant="out" size="sm" @click="pickTarget"><FolderOpen class="ic sm" />{{ t("选择位置…") }}</Btn>
          </div>
        </div>
        <div class="ds-group">
          <span class="label">{{ t("版本范围") }}</span>
          <Seg v-model="range" :options="RANGES" />
          <template v-if="range === 'part'">
            <div class="ds-row">{{ t("从") }} r<input v-model="from" :class="['input mono rev', { err: !!rangeBad }]" inputmode="numeric" :aria-label="t('起始版本号')" />{{ t("到") }} r<input v-model="to" :class="['input mono rev', { err: !!rangeBad }]" inputmode="numeric" :aria-label="t('结束版本号')" /></div>
            <span v-if="rangeBad" class="sv-fe">{{ rangeBad }}</span>
            <span v-else-if="Number(from) > 0" class="sv-fh">{{ t("不从 r0 开始的分段导出是增量文件，不能单独导入成新仓库。") }}</span>
          </template>
        </div>
        <label class="ds-check"><input v-model="deltas" type="checkbox" /><span>{{ t("使用体积更小的格式（差异存储）") }}<small>{{ t("只记录相邻版本之间的变化，文件更小，但导出明显更慢。") }}</small></span></label>
      </div>
    </template>
    <div v-else-if="job.running" class="ds-form">
      <div class="note ds-note">
        <span><b>{{ job.cancelling ? t("正在取消") : t("正在导出 {name}", { name: job.repo }) }}</b><div class="ds-path">{{ job.path }}</div>
          <div class="ds-prog">
            <div class="prog-meta"><span>{{ jobText(job) }}</span><span v-if="jobPct(job) !== null">{{ jobPct(job) }}%</span></div>
            <div :class="['prog-track', { ind: jobPct(job) === null }]"><div class="prog-fill" :style="{ width: `${jobPct(job) ?? 30}%` }" /></div>
          </div>
        </span>
      </div>
      <span class="sv-fh">{{ t("关掉这个窗口后导出会在后台继续，进度显示在底部状态舱。") }}</span>
    </div>
    <div v-else-if="done?.result" class="ds-form">
      <div class="note ds-note ok"><CircleCheck class="ic" /><span><b>{{ t("仓库导出完成") }}</b>{{ t("已导出 {range}，文件大小 {size}{took}。", { range: rangeText, size: formatBytes(done.result.bytes), took }) }}<div class="ds-path">{{ done.result.path }}</div></span></div>
      <div v-for="(w, i) in done.result.warnings" :key="i" class="note warn ds-note"><TriangleAlert class="ic" /><span class="ds-text">{{ w }}</span></div>
      <span class="sv-fh">{{ t("这份导出文件不含钩子、权限规则和用户账号。") }}</span>
    </div>
    <ErrNote v-else-if="failed" :title="failed.revision ? t('导出没有完成（在 r{rev} 中断）', { rev: failed.revision }) : t('导出没有完成')" :text="failed.error!.message" />
    <template #footer>
      <template v-if="exists">
        <span class="ds-why">{{ t("文件已经存在") }}</span>
        <Btn variant="out" @click="close">{{ t("取消") }}</Btn>
        <Btn variant="out" @click="renameAndStart">{{ t("改名并继续") }}</Btn>
        <Btn variant="red-soft" @click="startExport(true)">{{ t("覆盖并导出") }}</Btn>
      </template>
      <template v-else-if="!job">
        <span :class="['ds-why', { bad: !!exportWhy }]">{{ exportWhy }}</span>
        <Btn variant="out" @click="close">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!!exportWhy" @click="startExport()"><Download class="ic sm inv" />{{ t("开始导出") }}</Btn>
      </template>
      <template v-else-if="job.running">
        <Btn variant="red-soft" :disabled="job.cancelling" @click="dumps.cancel(job.node, job.repo)"><Square class="ic sm" />{{ t("取消导出") }}</Btn>
        <span class="ds-sp" />
        <Btn variant="primary" @click="close">{{ t("放到后台继续") }}</Btn>
      </template>
      <template v-else-if="done?.result">
        <Btn v-if="done.place === 'server'" variant="out" @click="copyText(done.result!.path)"><Copy class="ic sm" />{{ t("复制服务器路径") }}</Btn>
        <Btn v-else variant="out" @click="revealInFolder(done.result!.path)"><FolderOpen class="ic sm" />{{ t("在{app}中显示", { app: finder }) }}</Btn>
        <span class="ds-sp" />
        <Btn variant="primary" @click="close">{{ t("完成") }}</Btn>
      </template>
      <template v-else>
        <span class="ds-sp" />
        <Btn variant="out" @click="close">{{ t("关闭") }}</Btn>
        <Btn v-if="failed?.dump" variant="primary" @click="retryExport">{{ t("重试导出") }}</Btn>
      </template>
    </template>
  </Dialog>

  <Dialog :open="importing" :title="t('从文件导入新仓库')" :width="600" :icon="Upload" @close="close">
    <div v-if="!job" class="ds-form">
      <div class="ds-group">
        <span class="label">{{ t("导出文件（dump）") }}</span>
        <Seg v-if="sv.isRemote" :model-value="source" :options="SOURCES" @update:model-value="(v) => setSource(v as FilePlace)" />
        <div class="ds-row">
          <input v-model="file" :class="['input mono', { err: !!check?.problem || !!checkErr }]" type="text" spellcheck="false" :placeholder="source === 'server' ? t('服务器上的完整路径，以 / 开头') : ''" :aria-label="t('导出文件路径')" @input="resetCheck" @change="runCheck" />
          <Btn v-if="source === 'local'" variant="out" size="sm" @click="pickFile"><FolderOpen class="ic sm" />{{ t("选择文件…") }}</Btn>
          <Btn v-else variant="out" size="sm" :disabled="!file.trim()" :loading="checking" @click="runCheck">{{ t("检查文件") }}</Btn>
        </div>
        <span v-if="checking" class="sv-fh">{{ t("正在检查文件…") }}</span>
        <ErrNote v-else-if="checkErr" :title="t('读不到这个文件')" :text="checkErr" />
        <div v-else-if="check?.problem" :class="['note ds-note', check.problem === 'compressed' ? 'warn' : 'red']" data-problem><TriangleAlert class="ic" /><span><b>{{ PROBLEM[check.problem] }}</b><div class="ds-text">{{ check.message }}</div></span></div>
        <div v-else-if="check" class="note ds-note ok"><CircleCheck class="ic" /><span>{{ t("已识别 SVN 导出文件：大小 {size}", { size: formatBytes(check.bytes) }) }}<template v-if="check.first_revision !== null">{{ t("，开始版本 r{rev}", { rev: check.first_revision }) }}</template><template v-if="check.uuid"><T k="，原仓库标识 {uuid}"><template #uuid><span class="mono">{{ check.uuid }}</span></template></T></template>{{ t("。") }}</span></div>
      </div>
      <div class="ds-group">
        <label class="label" for="imp-name">{{ t("新仓库名称") }}</label>
        <input id="imp-name" v-model="name" :class="['input mono', { err: !!nameErr }]" type="text" spellcheck="false" autocapitalize="off" />
        <span v-if="nameErr" class="sv-fe"><CircleAlert />{{ nameErr }}</span>
      </div>
      <div class="ds-group">
        <span class="label">{{ t("仓库唯一标识（UUID）") }}</span>
        <div class="ds-opts" role="radiogroup" :aria-label="t('仓库唯一标识')">
          <button type="button" role="radio" :aria-checked="newUuid" :class="['ds-opt', { on: newUuid }]" @click="newUuid = true">{{ t("生成新的仓库标识（推荐）") }}<small>{{ t("适合复制出独立的新仓库，客户端不会和原仓库混淆。") }}</small></button>
          <button type="button" role="radio" :aria-checked="!newUuid" :class="['ds-opt', { on: !newUuid }]" @click="newUuid = false">{{ t("沿用原来的仓库标识") }}<small>{{ t("适合迁移到这里，同事的工作副本改个地址就能继续用。") }}</small></button>
        </div>
      </div>
    </div>
    <div v-else-if="job.running" class="ds-form">
      <div class="note ds-note">
        <span><b>{{ job.cancelling ? t("正在取消") : t("正在导入到新仓库 {name}", { name: job.repo }) }}</b><div class="ds-path">{{ job.path }}</div>
          <div class="ds-prog">
            <div class="prog-meta"><span>{{ jobText(job) }}</span><span v-if="jobPct(job) !== null">{{ jobPct(job) }}%</span></div>
            <div :class="['prog-track', { ind: jobPct(job) === null }]"><div class="prog-fill" :style="{ width: `${jobPct(job) ?? 30}%` }" /></div>
          </div>
        </span>
      </div>
      <span class="sv-fh">{{ t("取消后未建好的仓库会自动清理。关掉窗口后导入在后台继续，进度显示在底部状态舱。") }}</span>
    </div>
    <div v-else-if="done" class="ds-form">
      <div class="note ds-note ok"><CircleCheck class="ic" /><span><b>{{ t("已导入新仓库 {name}", { name: done.repo }) }}</b>{{ t("版本到 r{rev}", { rev: loadedRev }) }}<template v-if="done.load">{{ t("，") }}{{ done.load.newUuid ? t("已生成新的仓库标识") : t("已沿用原仓库标识") }}</template>{{ t("。") }}</span></div>
      <span class="sv-fh">{{ t("导出文件不含权限规则和钩子，请按需在「用户与权限」和「钩子」里配置。") }}</span>
    </div>
    <div v-else-if="failed" class="ds-form">
      <ErrNote :title="propError ? t('导入停下：历史提交的属性格式不规范') : (failed.revision ? t('导入失败（在 r{rev}）', { rev: failed.revision }) : t('导入失败'))" :text="failed.error!.message" />
      <span class="sv-fh">{{ t("未完成的仓库已自动清理（清理失败时上面会写明），原导出文件不受影响。") }}</span>
    </div>
    <template #footer>
      <template v-if="!job">
        <span :class="['ds-why', { bad: !!(check?.problem || nameErr || checkErr) }]">{{ importWhy }}</span>
        <Btn variant="out" @click="close">{{ t("取消") }}</Btn>
        <Btn variant="primary" :disabled="!!importWhy" @click="startImport()"><Upload class="ic sm inv" />{{ t("开始导入") }}</Btn>
      </template>
      <template v-else-if="job.running">
        <Btn variant="red-soft" :disabled="job.cancelling" @click="dumps.cancel(job.node, job.repo)"><Square class="ic sm" />{{ t("取消导入并清理") }}</Btn>
        <span class="ds-sp" />
        <Btn variant="primary" @click="close">{{ t("放到后台继续") }}</Btn>
      </template>
      <template v-else-if="done">
        <span class="ds-sp" />
        <Btn variant="out" @click="close">{{ t("关闭") }}</Btn>
        <Btn variant="primary" @click="openRepo">{{ t("打开新仓库") }}</Btn>
      </template>
      <template v-else-if="propError && failed?.load">
        <label class="ds-check"><input v-model="bypass" type="checkbox" />{{ t("跳过历史属性格式检查后重试（--bypass-prop-validation）") }}</label>
        <Btn variant="out" @click="close">{{ t("关闭") }}</Btn>
        <Btn variant="primary" :disabled="!bypass" @click="startImport(true)">{{ t("跳过检查并重新导入") }}</Btn>
      </template>
      <template v-else>
        <span class="ds-sp" />
        <Btn variant="out" @click="close">{{ t("关闭") }}</Btn>
        <Btn variant="primary" @click="backToForm">{{ t("返回修改设置") }}</Btn>
      </template>
    </template>
  </Dialog>
</template>
