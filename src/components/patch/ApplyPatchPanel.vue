<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, clauses } from "../../i18n";
import { FileInput, FileX, Info, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useNarrow } from "../../composables/useNarrow";
import { usePatchStore } from "../../stores/patch";
import { splitPath } from "../../utils/wc";
import PrecommitModal from "../commit/PrecommitModal.vue";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Skeleton from "../ui/Skeleton.vue";
import Dialog from "../ui/Dialog.vue";
import "../../styles/branch.css";
import "../../styles/precommit.css";
import "../../styles/aftercommit.css";
import "../../styles/diffplus.css";

/** 应用补丁（diff-plus handoff 5.2）：先 --dry-run 预览，路径对不上时自动去层，有打不上的就说清楚。 */
const pt = usePatchStore();
const a = pt.apply;
const narrow = useNarrow();

const pv = computed(() => a.preview);
const checking = computed(() => a.phase === "checking");
const name = computed(() => splitPath(a.file.replace(/\\/g, "/")).name);
const where = computed(() => splitPath(a.file.replace(/\\/g, "/")).dir.replace(/^\/Users\/[^/]+/, "~"));
const rejFile = computed(() => pv.value?.files.find((f) => f.rejected > 0) ?? null);
const allMissing = computed(() => !!pv.value && pv.value.is_patch && pv.value.missing === pv.value.files.length && pv.value.files.length > 0);
/** The level that would line every file up, when the current one does not. */
const goodStrip = computed(() => pv.value?.strips.find((s) => s.missing === 0 && s.found > 0 && s.strip !== a.strip) ?? null);
const topDir = computed(() => {
  const f = pv.value?.files[0]?.patch_path ?? "";
  const parts = f.split("/");
  return parts.slice(0, goodStrip.value?.strip ?? 1).join("/") + "/";
});
const STRIPS = [{ n: 0, get t() { return t("不去掉"); } }, { n: 1, get t() { return t("1 层"); } }, { n: 2, get t() { return t("2 层"); } }];
const showStrips = computed(() => !!pv.value && (pv.value.strips.filter((s) => s.found > 0).length > 0 && (pv.value.auto_strip || pv.value.strip > 0 || allMissing.value)));
const doneLabel = computed(() => (a.reverse ? t("撤掉补丁") : (pv.value?.rejected_hunks ?? 0) > 0 ? t("应用，跳过打不上的 {rejected_hunks} 处", { rejected_hunks: pv.value!.rejected_hunks }) : t("应用补丁")));
const cmd = computed(() => pv.value?.command ?? "");
function noteOf(f: NonNullable<typeof pv.value>["files"][number]): string {
  if (f.missing) return t("找不到");
  if (f.kind === "add") return a.reverse ? t("删除（补丁新增的），{added_lines} 行", { added_lines: f.added_lines }) : t("新增文件，{added_lines} 行", { added_lines: f.added_lines });
  if (f.rejected) return "";
  const parts = [t("{hunks} 处", { hunks: f.hunks })];
  if (f.offsets.length) parts.push(t("其中 {n} 处偏移了 {n2} 行", { n: f.offsets.length, n2: f.offsets[0].offset ?? 0 }));
  else if (f.fuzzy.length) parts.push(t("其中 {n} 处是模糊匹配", { n: f.fuzzy.length }));
  return clauses(parts);
}
const badge = (f: NonNullable<typeof pv.value>["files"][number]) => (f.missing ? "!" : f.kind === "add" ? "A" : f.kind === "delete" ? "D" : "M");
const sub = computed(() => `${name.value}　${where.value}`); // i18n-ignore: a wide space between two names
</script>

<template>
  <PrecommitModal
    :open="a.open && a.phase !== 'bad'"
    :title="a.reverse ? t('撤掉这个补丁') : t('应用补丁')"
    :sub="sub"
    tone="info"
    :width="narrow ? 540 : 600"
    :narrow="narrow"
    :card-class="a.leaving ? 'mgs acs to-pod' : 'mgs acs'"
    :body-max="narrow ? 360 : 520"
    closable
    @close="pt.closeApply()"
  >
    <template #icon><FileInput class="ic" /></template>
    <div class="mgs-b ap-b">
      <template v-if="checking && !pv">
        <div class="dry-sum"><span class="muted ap-l">{{ t('正在检查能不能打上…') }}</span><span class="mono ap-c">svn patch --dry-run</span></div>
        <div class="dry" aria-hidden="true"><div v-for="i in 4" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[60, 72, 52, 66][i - 1]}%`" /><Skeleton class="soft mg-sk-r" :w="36" :h="10" /></div></div>
      </template>
      <div v-else-if="a.phase === 'error'" class="note red" role="alert"><TriangleAlert class="ic" /><span>{{ t('没能检查这个补丁。') }}<span class="mono selectable ap-raw">{{ a.error }}</span></span></div>
      <template v-else-if="pv">
        <div v-if="pv.auto_strip" class="note info ap-strip" role="status">
          <Info class="ic" /><span><b>{{ t('已自动去掉路径开头的 {strip} 层（{topDir}）。', { strip: pv.strip, topDir }) }}</b>{{ t('补丁像是在上一层目录导出的，去掉以后 {n} 个文件都对上了。', { n: pv.files.length }) }}</span>
        </div>
        <div :key="`${a.strip}:${a.reverse}`" class="ap-body">
          <div class="dry-sum">
            <span v-if="allMissing" class="tag conf">{{ t('找不到 {missing} 个文件', { missing: pv.missing }) }}</span>
            <template v-else>
              <span class="tag neu">{{ t('能打上 {applicable} 个文件', { applicable: pv.applicable }) }}</span>
              <span v-if="pv.rejected_hunks" class="tag conf">{{ t('{rejected_hunks} 处打不上', { rejected_hunks: pv.rejected_hunks }) }}</span>
            </template>
            <span class="muted">{{ t('svn patch --dry-run 的结果，工作副本没有变化') }}</span>
          </div>
          <div v-if="showStrips" class="ap-lv"><span>{{ t('路径开头去掉') }}</span>
            <span class="ap-seg" role="radiogroup" :aria-label="t('路径开头去掉几层')"><button v-for="s in STRIPS" :key="s.n" type="button" role="radio" :aria-checked="a.strip === s.n" :class="{ on: a.strip === s.n }" @click="pt.setStrip(s.n)">{{ s.t }}</button></span>
          </div>
          <div class="dry ap-files">
            <div v-for="f in pv.files" :key="f.patch_path" :class="['fr', { cf: f.rejected > 0 || f.missing }]">
              <span :class="['badge', f.missing ? 'C' : f.kind === 'add' ? 'A' : f.kind === 'delete' ? 'D' : 'M']">{{ badge(f) }}</span>
              <span class="ell mono">{{ f.missing ? f.patch_path : splitPath(f.path).name }}</span>
              <span v-if="!f.missing" class="rv-dir ell mono">&lrm;{{ splitPath(f.path).dir }}&lrm;</span>
              <span v-if="f.local_changes" class="tag mod sm" :title="t('这个文件有本地改动，补丁会打在改动之上')">{{ t('本地改动') }}</span>
              <span v-if="f.rejected" class="tag conf sm ap-r">{{ t('{rejected} 处打不上', { rejected: f.rejected }) }}</span>
              <span v-else class="why2">{{ noteOf(f) }}</span>
            </div>
          </div>
          <div v-if="allMissing" class="note warn" role="alert">
            <TriangleAlert class="ic" />
            <span v-if="goodStrip"><b>{{ t('补丁里的路径多了一层。') }}</b><T k="路径都以 {dir} 开头，工作副本里没有这一层。去掉开头 {strip} 层后 {found} 个文件都能对上。" :params="{ strip: goodStrip.strip, found: goodStrip.found }"><template #dir><span class="mono">{{ topDir }}</span></template></T></span>
            <span v-else><b>{{ t('补丁里的文件在这个工作副本里都找不到。') }}</b>{{ t('可能是给别的项目的。') }}</span>
          </div>
          <div v-else-if="rejFile" class="note warn" role="alert">
            <TriangleAlert class="ic" />
            <span><b>{{ t('{name} 第 {old_start} 行打不上。', { name: splitPath(rejFile.path).name, old_start: rejFile.rejected_hunks[0]?.old_start }) }}</b><T k="和本地内容对不上。其余改动照常打上；这一处会存成 {file}，对照着手动改。"><template #file><span class="mono">{{ splitPath(rejFile.path).name }}.svnpatch.rej</span></template></T></span>
          </div>
          <Checkbox :model-value="a.reverse" @update:model-value="pt.setReverse($event)"><span class="ap-rv"><b>{{ t('反过来打') }}</b><span>{{ t('撤掉这个补丁带来的改动（--reverse-diff）') }}</span></span></Checkbox>
          <div class="mg-cmd"><span>{{ t('将执行') }}</span><span class="mono">{{ cmd.replace("--dry-run ", "") }}</span></div>
          <div v-if="!allMissing" class="note info"><Info class="ic" /><span>{{ t('应用前时光机会先存一份这 {n} 个文件，打错了可以退回到操作之前。', { n: pv.files.filter((f) => !f.missing).length }) }}</span></div>
        </div>
      </template>
    </div>
    <template #footer>
      <Btn variant="ghost" :disabled="a.running" @click="pt.chooseOther()">{{ t('换一个文件…') }}</Btn>
      <span class="pk-acts">
        <Btn variant="out" data-autofocus @click="pt.closeApply()">{{ t('取消') }}</Btn>
        <Btn variant="primary" :disabled="!pt.canApply" :title="allMissing ? t('补丁里的文件在这个工作副本里都找不到，可能是给别的项目的') : undefined" @click="pt.runApply()"><FileInput class="ic" />{{ doneLabel }}</Btn>
      </span>
    </template>
  </PrecommitModal>

  <!-- 不是补丁文件 -->
  <Dialog :open="a.open && a.phase === 'bad'" :title="t('这个文件不是补丁')" size="sm" danger :icon="FileX" @close="pt.closeApply()">
    <p class="dlg-desc" style="margin: 0"><T k="{name} 里没有找到差异内容。补丁是 svn diff 或 git diff 的输出，一般以 .patch 或 .diff 结尾。"><template #name><b>{{ name }}</b></template></T></p>
    <pre v-if="pv?.raw" class="state-code selectable">{{ pv.raw }}</pre>
    <template #footer>
      <Btn variant="out" @click="pt.chooseOther()">{{ t('换一个文件…') }}</Btn>
      <Btn variant="primary" @click="pt.closeApply()">{{ t('关闭') }}</Btn>
    </template>
  </Dialog>
</template>
