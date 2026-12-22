<script setup lang="ts">
import { t, clauses } from "../../i18n";
import { ArrowLeft, Copy, GitCompareArrows, CopyPlus, Download, Ellipsis, FileDown, FileQuestion, Folder, FolderDown, Info, Lock, Maximize2, TriangleAlert } from "lucide-vue-next";
import { computed, watch } from "vue";
import BlameView from "../diff/BlameView.vue";
import ImageCompare from "../image/ImageCompare.vue";
import DiffCode from "../diff/DiffCode.vue";
import { langOf, segments } from "../diff/syntax";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import Skeleton from "../ui/Skeleton.vue";
import { PREVIEW_MAX, useRepoStore } from "../../stores/repo";
import { fmtSize, fmtWhen, nameOf } from "../../utils/files";
import { bytesText, fileIcon, isBranchLayer, kindWord } from "../../utils/repo";
import "../../styles/diff.css";
import "../../styles/repo.css";

const emit = defineEmits<{ menu: [x: number, y: number] }>();
const repo = useRepoStore();

const p = computed(() => repo.target);
const e = computed(() => repo.targetEntry);
const isDir = computed(() => repo.targetIsDir);
const d = computed(() => repo.targetDetail);
const tab = computed(() => (isDir.value && repo.tab === "pv" ? "props" : repo.tab));
const name = computed(() => (p.value ? nameOf(p.value) : repo.current ? repo.nameOfBm(repo.current) : t("仓库")));
const last = computed(() => d.value.log?.[0] ?? null);
const lock = computed(() => e.value?.lock ?? null);
const multi = computed(() => repo.multi.length > 1);
const dirFailed = computed(() => repo.dirs[p.value]?.phase === "error");
const dirCounts = computed(() => {
  const dir = repo.dirs[p.value];
  if (!dir || (dir.phase !== "ready" && !dir.items.length)) return null;
  const list = dir.items;
  const nd = list.filter((x) => x.kind === "dir").length;
  return { dirs: nd, files: list.length - nd };
});
const urlText = computed(() => repo.urlFor(p.value));
const textLines = computed(() => {
  const t = d.value.cat?.text;
  if (t == null) return [];
  const lang = langOf(nameOf(p.value));
  const lines = t.replace(/\r\n/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  return lines.slice(0, 4000).map((x, i) => ({ n: i + 1, segs: segments(x, lang) }));
});
const totalLines = computed(() => (d.value.cat?.text ?? "").split("\n").length);
const imgSrc = computed(() => (d.value.cat?.kind === "image" && d.value.cat.base64 ? `data:${d.value.cat.mime ?? "image/png"};base64,${d.value.cat.base64}` : ""));

/** The picture's previous version: the next entry of the file's history after the one being looked at. */
const prevRev = computed(() => {
  const log = d.value.log;
  if (!log || !p.value || isDir.value || d.value.cat?.kind !== "image") return null;
  const cur = e.value?.rev ?? log[0]?.revision;
  const i = log.findIndex((l) => l.revision <= cur);
  return i >= 0 ? (log[i + 1]?.revision ?? null) : null;
});
const curRev = computed(() => {
  const log = d.value.log;
  const cur = e.value?.rev ?? log?.[0]?.revision;
  return cur ?? null;
});

// Load what the open tab needs when the target or the tab changes.
watch(
  () => [repo.target, repo.tab, repo.rev, repo.multi.length] as const,
  () => {
    if (!repo.current || repo.multi.length > 1) return;
    void repo.loadDetail(repo.target);
    if (repo.tab === "props" || isDir.value) void repo.loadProps(repo.target);
  },
  { immediate: true },
);

const TABS_FILE = [
  { value: "pv" as const, get label() { return t("预览"); } },
  { value: "props" as const, get label() { return t("属性"); } },
  { value: "hist" as const, get label() { return t("历史"); } },
];
const TABS_DIR = [
  { value: "props" as const, get label() { return t("属性"); } },
  { value: "hist" as const, get label() { return t("历史"); } },
];

const PROP_NOTE: Record<string, string> = {
  get "svn:externals"() { return t("外部定义"); },
  get "svn:needs-lock"() { return t("改之前要先锁定"); },
  get "svn:ignore"() { return t("忽略规则"); },
  get "svn:mime-type"() { return t("内容类型"); },
  get "svn:executable"() { return t("可执行"); },
  get "svn:eol-style"() { return t("换行风格"); },
  get "svn:keywords"() { return t("关键字替换"); },
  get "svn:mergeinfo"() { return t("合并记录"); },
  get "svn:global-ignores"() { return t("全局忽略规则"); },
};
function propText(name: string, v: string) {
  const lines = v.split("\n");
  if (name === "svn:mergeinfo" && lines.length > 3) return t("{n}\n… 共 {n2} 行", { n: lines.slice(0, 3).join("\n"), n2: lines.length });
  return v;
}
const lockWhen = computed(() => fmtWhen(lock.value?.created));
const bigNote = computed(() => {
  const c = d.value.cat;
  if (!c?.truncated) return "";
  return t("文件有 {n}，只显示前 {n2}（约 {n3} 行）。", { n: bytesText(c.size), n2: bytesText(PREVIEW_MAX), n3: totalLines.value.toLocaleString("en-US") });
});
const mimeText = computed(() => d.value.cat?.mime ?? t("没有 svn:mime-type"));
const sizeText = computed(() => (e.value && e.value.kind === "file" ? fmtSize(e.value.size) : ""));
function useRev(n: number) {
  void repo.setRev(n);
}
function openMenu(ev: MouseEvent) {
  const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
  emit("menu", r.right - 220, r.bottom + 6);
}
function exportIt() {
  repo.openDialog({ kind: "export", url: repo.urlFor(p.value), file: !isDir.value, name: name.value, rev: repo.past ? repo.rev : null, fromHistory: null });
}
function copyTo() {
  if (isBranchLayer(p.value) && isDir.value && !repo.past) repo.openDialog({ kind: "copy", path: p.value, as: "branch" });
  else repo.openDialog({ kind: "copy", path: p.value, as: "copy" });
}
void Info;
void Download;
</script>

<template>
  <section class="paper rb-insp" :aria-label="t('检查栏')">
    <template v-if="multi">
      <div class="ins-h"><div class="t"><div class="fn">{{ t('已选 {n} 项', { n: repo.multi.length }) }}</div><div class="fk">{{ t('在表格上方的选择条里移动、复制或删除') }}</div></div></div>
    </template>
    <template v-else>
      <div class="ins-h">
        <Btn v-if="repo.wide" variant="ghost" size="sm" class="back" @click="repo.setWide(null)"><ArrowLeft class="ic sm" />{{ t('列表') }}</Btn>
        <div :class="['tile', { dir: isDir }]"><component :is="isDir ? Folder : fileIcon(name)" /></div>
        <div class="t">
          <div class="fn" :title="name">{{ name }}</div>
          <div class="fk">{{ clauses([e ? kindWord(e) : t("目录"), sizeText, !e && p === "" ? t("仓库根目录") : ""].filter(Boolean)) }}</div>
        </div>
        <Seg v-if="repo.wide && repo.wide !== 'img' && !isDir" :model-value="repo.wide" :options="[{ value: 'pv', label: t('内容') }, { value: 'blame', label: t('逐行追溯') }]" @update:model-value="repo.setWide($event as 'pv' | 'blame')" />
        <Btn v-if="e" variant="ghost" size="sm" icon :title="t('更多')" :aria-label="t('更多')" @click="openMenu"><Ellipsis /></Btn>
      </div>
      <div class="ins-url">
        <span class="mono" :title="urlText">{{ urlText }}</span>
        <span v-if="repo.past" class="at">@{{ repo.rev }}</span>
        <Btn variant="ghost" size="xs" icon :title="t('复制地址')" :aria-label="t('复制地址')" @click="repo.copyUrl(p)"><Copy /></Btn>
      </div>

      <template v-if="!repo.wide">
        <div class="ins-facts">
          <span>{{ t('最后修改') }}</span>
          <span v-if="d.logPhase === 'loading' && !last && !e"><Skeleton :w="150" :h="10" /></span>
          <span v-else-if="e || last"><span class="mono">r{{ e?.rev ?? last?.revision }}</span>　{{ e?.author ?? last?.author }}　{{ fmtWhen(e?.date ?? last?.date, true) }}</span>
          <span v-else>—</span>
          <span>{{ t('提交说明') }}</span>
          <span v-if="last" class="fmsg">{{ last.message.split("\n")[0] || t("（没有说明）") }}</span>
          <span v-else-if="d.logPhase === 'loading'"><Skeleton :w="190" :h="10" /></span>
          <span v-else>—</span>
          <template v-if="isDir">
            <span>{{ t('内容') }}</span>
            <span v-if="dirCounts">{{ t('{dirs} 个目录，{files} 个文件', { dirs: dirCounts.dirs, files: dirCounts.files }) }}</span>
            <span v-else>{{ dirFailed ? t("没能读取") : t("正在读取…") }}</span>
          </template>
        </div>
        <div v-if="lock" class="ins-lock">
          <Lock />
          <div>{{ lockWhen ? t("{owner} 锁定了这个文件，{when}", { owner: lock.owner, when: lockWhen }) : t("{owner} 锁定了这个文件", { owner: lock.owner }) }}<template v-if="lock.comment">　<q>{{ lock.comment }}</q></template><br />{{ t('别人解锁前，你可以看、可以导出，但提交不了对它的修改。') }}</div>
        </div>
        <div class="ins-tabs">
          <Seg :model-value="tab" :options="isDir ? TABS_DIR : TABS_FILE" @update:model-value="repo.setTab($event as 'pv' | 'props' | 'hist')" />
        </div>
      </template>

      <!-- 主体 -->
      <div :key="`${p}:${tab}:${repo.wide}`" class="ins-b swap">
        <!-- 和上一版比较（图片） -->
        <ImageCompare
          v-if="repo.wide === 'img' && prevRev != null && curRev != null"
          :left="{ url: urlText, rev: prevRev }"
          :right="{ url: urlText, rev: curRev }"
          :left-label="`r${prevRev}`"
          :right-label="`r${curRev}`"
          :name="name"
          :svg="false"
        />
        <!-- 逐行追溯 -->
        <template v-else-if="repo.wide === 'blame'">
          <div v-if="d.blamePhase === 'loading'" class="ins-sk"><Skeleton v-for="w in [260, 330, 210, 300, 240, 280, 190]" :key="w" :w="w" /></div>
          <div v-else-if="d.blamePhase === 'error'" class="pv-bin"><div class="ic-box"><TriangleAlert /></div><h4>{{ t('没能逐行追溯') }}</h4><p>{{ d.blameErr }}</p></div>
          <BlameView v-else-if="d.blame" class="h2-blame" :lines="d.blame" @jump="useRev" />
        </template>
        <!-- 预览 -->
        <template v-else-if="tab === 'pv'">
          <div v-if="d.catPhase === 'loading' || d.catPhase === 'idle'" class="ins-sk"><Skeleton v-for="w in [250, 310, 180, 290, 230, 270]" :key="w" :w="w" /></div>
          <div v-else-if="d.catPhase === 'error'" class="pv-bin"><div class="ic-box"><TriangleAlert /></div><h4>{{ t('没能读取这个文件') }}</h4><p>{{ d.catErr }}</p><div class="btns"><Btn size="sm" variant="out" @click="repo.loadCat(p, true)">{{ t('重试') }}</Btn></div></div>
          <template v-else-if="d.cat?.kind === 'text'">
            <div v-if="bigNote" class="pv-strip"><TriangleAlert /><span>{{ bigNote }}</span><Btn variant="ghost" size="xs" @click="exportIt">{{ t('导出完整文件') }}</Btn></div>
            <div class="pv-code" tabindex="0"><div v-for="l in textLines" :key="l.n" class="pl"><span class="g">{{ l.n }}</span><span class="c"><DiffCode :segs="l.segs" /></span></div></div>
          </template>
          <div v-else-if="d.cat?.kind === 'image'" class="pv-img">
            <div class="frame"><img v-if="imgSrc" :src="imgSrc" :alt="name" /><span v-else style="color: var(--ink-3); font-size: 12px">{{ t('图片较大（{n}），导出后查看', { n: bytesText(d.cat.size) }) }}</span></div>
            <div class="cap">{{ clauses([bytesText(d.cat.size), d.cat.mime ? d.cat.mime.replace("image/", "").toUpperCase() : ""].filter(Boolean)) }}</div>
            <Btn v-if="prevRev != null" variant="out" size="sm" class="ix-prev" @click="repo.setWide('img')"><GitCompareArrows class="ic sm" />{{ t('和上一版比较') }}<span class="mono muted">r{{ prevRev }}</span></Btn>
          </div>
          <div v-else class="pv-bin">
            <div class="ic-box"><FileQuestion /></div>
            <h4>{{ t('二进制文件，不能在这里预览') }}</h4>
            <p>{{ t('{kind}，{size}。导出到本地后用对应的应用打开。', { kind: kindWord(e ?? { name, kind: "file" }), size: bytesText(d.cat?.size ?? e?.size) }) }}</p>
            <span class="mono">{{ mimeText }}</span>
            <div class="btns"><Btn size="sm" variant="ton" @click="repo.openWithApp([p])">{{ t('用默认程序打开') }}</Btn></div>
          </div>
        </template>
        <!-- 属性 -->
        <template v-else-if="tab === 'props'">
          <div v-if="d.propsPhase !== 'ready' && d.propsPhase !== 'error'" class="ins-sk"><Skeleton v-for="w in [120, 260, 90, 220]" :key="w" :w="w" /></div>
          <div v-else-if="d.propsPhase === 'error'" class="pv-bin"><h4>{{ t('没能读取属性') }}</h4><div class="btns"><Btn size="sm" variant="out" @click="repo.loadProps(p, true)">{{ t('重试') }}</Btn></div></div>
          <div v-else class="pr-list">
            <p v-if="!d.props?.length" class="ins-sum">{{ t('没有 svn 属性') }}</p>
            <div v-for="pr in d.props" :key="pr.name" class="pr">
              <div class="k">{{ pr.name }}<span v-if="PROP_NOTE[pr.name]" class="muted">{{ PROP_NOTE[pr.name] }}</span></div>
              <div class="v">{{ propText(pr.name, pr.value) }}</div>
            </div>
            <div class="pr-note"><Info />{{ t('这里只能看。要改属性，检出后在工作副本里改，再提交。') }}</div>
          </div>
        </template>
        <!-- 历史 -->
        <template v-else>
          <div v-if="d.logPhase === 'loading' && !d.log" class="ins-sk"><Skeleton v-for="w in [230, 280, 200, 260, 240]" :key="w" :w="w" :h="12" /></div>
          <div v-else-if="d.logPhase === 'error'" class="pv-bin"><h4>{{ t('没能读取历史') }}</h4><div class="btns"><Btn size="sm" variant="out" @click="repo.loadDetail(p, true)">{{ t('重试') }}</Btn></div></div>
          <div v-else class="hs-list">
            <div v-for="l in d.log" :key="l.revision" :class="['hs', { on: repo.rev === l.revision }]" role="button" tabindex="0" :title="t('用 r{revision} 看', { revision: l.revision })" @click="useRev(l.revision)" @keydown.enter="useRev(l.revision)">
              <span class="r">r{{ l.revision }}</span>
              <span class="m">{{ l.message.split("\n")[0] || t("（没有说明）") }}</span>
              <span class="w">{{ l.author }}　{{ fmtWhen(l.date) }}</span>
            </div>
            <div v-if="d.log" class="hs-more">
              {{ t('svn log 读了最近 {n} 条', { n: d.log.length }) }}
              <Btn v-if="d.logMore" variant="link" size="xs" :loading="d.logPhase === 'loading'" @click="repo.loadMoreLog(p)">{{ t('再读 20 条') }}</Btn>
            </div>
          </div>
        </template>
      </div>

      <div v-if="!repo.wide" class="ins-act">
        <template v-if="isDir">
          <Btn variant="ton" size="sm" @click="repo.openCheckout(p)"><FolderDown class="ic sm" />{{ t('检出…') }}</Btn>
          <Btn variant="out" size="sm" @click="exportIt"><FileDown class="ic sm" />{{ t('导出…') }}</Btn>
          <span class="sp" />
          <Btn v-if="p" variant="ghost" size="sm" @click="copyTo"><CopyPlus class="ic sm" />{{ isBranchLayer(p) && !repo.past ? t("新建分支…") : t("复制到…") }}</Btn>
        </template>
        <template v-else>
          <Btn variant="out" size="sm" @click="exportIt"><FileDown class="ic sm" />{{ t('导出…') }}</Btn>
          <Btn variant="out" size="sm" :disabled="d.cat?.kind === 'binary' || d.cat?.kind === 'image'" @click="repo.setWide('blame')">{{ t('逐行追溯') }}</Btn>
          <span class="sp" />
          <Btn variant="ghost" size="sm" icon :title="t('展开预览')" :aria-label="t('展开预览')" @click="repo.setWide('pv')"><Maximize2 /></Btn>
        </template>
      </div>
    </template>
  </section>
</template>
