<script setup lang="ts">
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
const STRIPS = [{ n: 0, t: "不去掉" }, { n: 1, t: "1 层" }, { n: 2, t: "2 层" }];
const showStrips = computed(() => !!pv.value && (pv.value.strips.filter((s) => s.found > 0).length > 0 && (pv.value.auto_strip || pv.value.strip > 0 || allMissing.value)));
const doneLabel = computed(() => (a.reverse ? "撤掉补丁" : (pv.value?.rejected_hunks ?? 0) > 0 ? `应用，跳过打不上的 ${pv.value!.rejected_hunks} 处` : "应用补丁"));
const cmd = computed(() => pv.value?.command ?? "");
function noteOf(f: NonNullable<typeof pv.value>["files"][number]): string {
  if (f.missing) return "找不到";
  if (f.kind === "add") return a.reverse ? `删除（补丁新增的），${f.added_lines} 行` : `新增文件，${f.added_lines} 行`;
  if (f.rejected) return "";
  const parts = [`${f.hunks} 处`];
  if (f.offsets.length) parts.push(`其中 ${f.offsets.length} 处偏移了 ${f.offsets[0].offset ?? 0} 行`);
  else if (f.fuzzy.length) parts.push(`其中 ${f.fuzzy.length} 处是模糊匹配`);
  return parts.length > 1 ? `${parts[0]}，${parts[1]}` : parts[0];
}
const badge = (f: NonNullable<typeof pv.value>["files"][number]) => (f.missing ? "!" : f.kind === "add" ? "A" : f.kind === "delete" ? "D" : "M");
</script>

<template>
  <PrecommitModal
    :open="a.open && a.phase !== 'bad'"
    :title="a.reverse ? '撤掉这个补丁' : '应用补丁'"
    :sub="`${name}　${where}`"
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
        <div class="dry-sum"><span class="muted ap-l">正在检查能不能打上…</span><span class="mono ap-c">svn patch --dry-run</span></div>
        <div class="dry" aria-hidden="true"><div v-for="i in 4" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[60, 72, 52, 66][i - 1]}%`" /><Skeleton class="soft mg-sk-r" :w="36" :h="10" /></div></div>
      </template>
      <div v-else-if="a.phase === 'error'" class="note red" role="alert"><TriangleAlert class="ic" /><span>没能检查这个补丁。<span class="mono selectable ap-raw">{{ a.error }}</span></span></div>
      <template v-else-if="pv">
        <div v-if="pv.auto_strip" class="note info ap-strip" role="status">
          <Info class="ic" /><span><b>已自动去掉路径开头的 {{ pv.strip }} 层（{{ topDir }}）。</b>补丁像是在上一层目录导出的，去掉以后 {{ pv.files.length }} 个文件都对上了。</span>
        </div>
        <div :key="`${a.strip}:${a.reverse}`" class="ap-body">
          <div class="dry-sum">
            <span v-if="allMissing" class="tag conf">找不到 {{ pv.missing }} 个文件</span>
            <template v-else>
              <span class="tag neu">能打上 {{ pv.applicable }} 个文件</span>
              <span v-if="pv.rejected_hunks" class="tag conf">{{ pv.rejected_hunks }} 处打不上</span>
            </template>
            <span class="muted">svn patch --dry-run 的结果，工作副本没有变化</span>
          </div>
          <div v-if="showStrips" class="ap-lv"><span>路径开头去掉</span>
            <span class="ap-seg" role="radiogroup" aria-label="路径开头去掉几层"><button v-for="s in STRIPS" :key="s.n" type="button" role="radio" :aria-checked="a.strip === s.n" :class="{ on: a.strip === s.n }" @click="pt.setStrip(s.n)">{{ s.t }}</button></span>
          </div>
          <div class="dry ap-files">
            <div v-for="f in pv.files" :key="f.patch_path" :class="['fr', { cf: f.rejected > 0 || f.missing }]">
              <span :class="['badge', f.missing ? 'C' : f.kind === 'add' ? 'A' : f.kind === 'delete' ? 'D' : 'M']">{{ badge(f) }}</span>
              <span class="ell mono">{{ f.missing ? f.patch_path : splitPath(f.path).name }}</span>
              <span v-if="!f.missing" class="rv-dir ell mono">&lrm;{{ splitPath(f.path).dir }}&lrm;</span>
              <span v-if="f.local_changes" class="tag mod sm" title="这个文件有本地改动，补丁会打在改动之上">本地改动</span>
              <span v-if="f.rejected" class="tag conf sm ap-r">{{ f.rejected }} 处打不上</span>
              <span v-else class="why2">{{ noteOf(f) }}</span>
            </div>
          </div>
          <div v-if="allMissing" class="note warn" role="alert">
            <TriangleAlert class="ic" />
            <span v-if="goodStrip"><b>补丁里的路径多了一层。</b>路径都以 <span class="mono">{{ topDir }}</span> 开头，工作副本里没有这一层。去掉开头 {{ goodStrip.strip }} 层后 {{ goodStrip.found }} 个文件都能对上。</span>
            <span v-else><b>补丁里的文件在这个工作副本里都找不到。</b>可能是给别的项目的。</span>
          </div>
          <div v-else-if="rejFile" class="note warn" role="alert">
            <TriangleAlert class="ic" />
            <span><b>{{ splitPath(rejFile.path).name }} 第 {{ rejFile.rejected_hunks[0]?.old_start }} 行打不上。</b>和本地内容对不上。其余改动照常打上；这一处会存成 <span class="mono">{{ splitPath(rejFile.path).name }}.svnpatch.rej</span>，对照着手动改。</span>
          </div>
          <Checkbox :model-value="a.reverse" @update:model-value="pt.setReverse($event)"><span class="ap-rv"><b>反过来打</b><span>撤掉这个补丁带来的改动（--reverse-diff）</span></span></Checkbox>
          <div class="mg-cmd"><span>将执行</span><span class="mono">{{ cmd.replace("--dry-run ", "") }}</span></div>
          <div v-if="!allMissing" class="note info"><Info class="ic" /><span>应用前时光机会先存一份这 {{ pv.files.filter((f) => !f.missing).length }} 个文件，打错了可以退回到操作之前。</span></div>
        </div>
      </template>
    </div>
    <template #footer>
      <Btn variant="ghost" :disabled="a.running" @click="pt.chooseOther()">换一个文件…</Btn>
      <span class="pk-acts">
        <Btn variant="out" data-autofocus @click="pt.closeApply()">取消</Btn>
        <Btn variant="primary" :disabled="!pt.canApply" :title="allMissing ? '补丁里的文件在这个工作副本里都找不到，可能是给别的项目的' : undefined" @click="pt.runApply()"><FileInput class="ic" />{{ doneLabel }}</Btn>
      </span>
    </template>
  </PrecommitModal>

  <!-- 不是补丁文件 -->
  <Dialog :open="a.open && a.phase === 'bad'" title="这个文件不是补丁" size="sm" danger :icon="FileX" @close="pt.closeApply()">
    <p class="dlg-desc" style="margin: 0"><b>{{ name }}</b> 里没有找到差异内容。补丁是 svn diff 或 git diff 的输出，一般以 .patch 或 .diff 结尾。</p>
    <pre v-if="pv?.raw" class="state-code selectable">{{ pv.raw }}</pre>
    <template #footer>
      <Btn variant="out" @click="pt.chooseOther()">换一个文件…</Btn>
      <Btn variant="primary" @click="pt.closeApply()">关闭</Btn>
    </template>
  </Dialog>
</template>
