<script setup lang="ts">
import { t, listText } from "../../i18n";
import { ChevronLeft, CircleAlert, CircleCheck, Eye, Info, TriangleAlert, Undo2 } from "lucide-vue-next";
import { computed } from "vue";
import { useRevertStore } from "../../stores/revert";
import { monthDay } from "../../utils/branch";
import { useNarrow } from "../../composables/useNarrow";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import PrecommitModal from "../commit/PrecommitModal.vue";
import "../../styles/branch.css";
import "../../styles/aftercommit.css";

/**
 * 撤销提交面板（after-commit handoff 2.2、2.3，560 宽，960 为 520）：版本轨道、前置检查、命令、预览。
 * 结构和合并面板一样；点「撤销」后面板收进状态舱。
 */
const rv = useRevertStore();
const p = rv.panel;
const narrow = useNarrow();

const multi = computed(() => p.revs.length > 1);
const infos = computed(() => p.pre?.revisions ?? []);
const doneLabel = computed(() => (multi.value ? t("撤销 {n} 个提交", { n: p.revs.length }) : t("撤销这次提交")));
const dry = computed(() => {
  const files = p.preview?.files ?? [];
  const real = files.filter((f) => !f.mergeinfo);
  return { files: real, back: real.filter((f) => !f.conflict).length, cf: real.filter((f) => f.conflict) };
});
const prevRev = computed(() => Math.min(...p.revs) - 1);
const whyOf = (f: { status: string; conflict: boolean }) =>
  f.conflict ? t("会冲突") : f.status === "A" ? (multi.value ? t("恢复（这些提交删除的）") : t("恢复（这次提交删除的）")) : f.status === "D" ? (multi.value ? t("删除（这些提交新增的）") : t("删除（这次提交新增的）")) : multi.value ? t("改回撤销前的样子") : t("改回 r{rev} 的样子", { rev: prevRev.value ?? "" });
function onClose() {
  if (p.step === "preview") p.step = "form";
  else rv.close();
}
</script>

<template>
  <PrecommitModal
    :open="p.open && !p.hidden"
    :title="multi ? t('撤销 {n} 个提交', { n: p.revs.length }) : t('撤销 r{rev}', { rev: p.revs[0] ?? '' })"
    :sub="multi ? t('把这些提交的改动反着做一遍。结果先留在本地，检查过再提交；服务器上的历史不会被改写。') : t('把这次提交的改动反着做一遍。结果先留在本地，检查过再提交；服务器上的历史不会被改写。')"
    tone="info"
    :width="narrow ? 520 : 560"
    :narrow="narrow"
    :card-class="p.leaving ? 'mgs acs to-pod' : 'mgs acs'"
    :body-max="narrow ? 360 : 520"
    closable
    @close="onClose"
  >
    <template #icon><Undo2 class="ic" /></template>
    <Transition name="mg-step" mode="out-in">
      <!-- 预览 -->
      <div v-if="p.step === 'preview'" key="preview" class="mgs-b">
        <div class="brs-h">
          <Btn variant="ghost" size="sm" icon :aria-label="t('返回')" @click="p.step = 'form'"><ChevronLeft /></Btn>
          <b>{{ t("预览撤销结果") }}</b><span class="mono">svn merge --dry-run</span>
        </div>
        <template v-if="p.pvPhase === 'loading'">
          <div class="dry-sum"><span class="muted" style="margin-left: 0">{{ t("正在预览，工作副本没有变化…") }}</span></div>
          <div class="dry" aria-hidden="true"><div v-for="i in 4" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[60, 72, 52, 66][i - 1]}%`" /><Skeleton class="soft mg-sk-r" :w="36" :h="10" /></div></div>
        </template>
        <div v-else-if="p.pvPhase === 'error'" class="note red" role="alert">
          <CircleAlert class="ic" /><span>{{ t("没能预览。") }}<span class="mono selectable" style="display: block; margin-top: 2px; font-size: 11px">{{ p.pvError }}</span></span>
        </div>
        <template v-else>
          <div class="dry-sum">
            <span v-if="dry.back" class="tag neu">{{ t("改回去 {n}", { n: dry.back }) }}</span>
            <span v-if="dry.cf.length" class="tag conf">{{ t("会冲突 {n}", { n: dry.cf.length }) }}</span>
            <span class="muted">{{ t("{revs} 的改动反着做一遍", { revs: rv.revText }) }}</span>
          </div>
          <div class="dry">
            <div v-for="f in dry.files" :key="f.path" :class="['fr', { cf: f.conflict }]">
              <span :class="['badge', f.conflict ? 'C' : f.status === 'A' ? 'A' : f.status === 'D' ? 'D' : 'M']">{{ f.conflict ? "C" : f.status === "A" ? "A" : f.status === "D" ? "D" : "M" }}</span>
              <span class="ell mono">{{ f.path.split("/").pop() }}</span>
              <span class="rv-dir ell mono">{{ f.path.includes("/") ? f.path.slice(0, f.path.lastIndexOf("/")) : "" }}</span>
              <span class="why2">{{ whyOf(f) }}</span>
            </div>
            <div v-if="!dry.files.length" class="fr"><span class="why2" style="margin: 0">{{ t("这些提交不会改动任何文件") }}</span></div>
          </div>
          <div v-if="dry.cf.length" class="note warn">
            <TriangleAlert class="ic" /><span>{{ dry.cf.length > 1 ? t('{names} 在 {revs} 之后又改过同一处。撤销会照常完成，这些文件会进入冲突状态，解决后才能提交。', { names: listText(dry.cf.map((f) => f.path.split("/").pop() ?? "")), revs: rv.revText }) : t('{names} 在 {revs} 之后又改过同一处。撤销会照常完成，这个文件会进入冲突状态，解决后才能提交。', { names: listText(dry.cf.map((f) => f.path.split("/").pop() ?? "")), revs: rv.revText }) }}</span>
          </div>
          <div v-else class="note"><Info class="ic" /><span>{{ t("没有会冲突的文件。撤销后这 {n} 处改动都是本地改动，检查过再提交。", { n: dry.files.length }) }}</span></div>
        </template>
      </div>

      <!-- 确认 -->
      <div v-else key="form" class="mgs-b">
        <div v-if="rv.block?.kind === 'local'" class="blk" role="alert">
          <span class="bi"><CircleAlert /></span>
          <div>
            <h5>{{ rv.block.conflicts ? t("有 {n} 个本地改动，其中 {c} 个冲突", { n: rv.block.n, c: rv.block.conflicts }) : t("有 {n} 个本地改动", { n: rv.block.n }) }}</h5>
            <p>{{ t("撤销的结果会和这些改动混在一起，出了问题分不开。先提交或贮藏，冲突要先解决。") }}</p>
            <div class="acts">
              <Btn v-if="rv.block.conflicts" variant="out" size="xs" @click="rv.goResolve()">{{ t("去解决冲突") }}</Btn>
              <template v-else>
                <Btn variant="out" size="xs" @click="rv.goCommit()">{{ t("去提交") }}</Btn>
                <Btn variant="out" size="xs" @click="rv.stashFirst()">{{ t("贮藏改动…") }}</Btn>
              </template>
            </div>
          </div>
        </div>
        <div v-else-if="rv.block?.kind === 'mixed'" class="blk warn" role="alert">
          <span class="bi"><TriangleAlert /></span>
          <div>
            <h5>{{ t("工作副本里的版本不一致（r{min} 到 r{max}）", { min: rv.block.min, max: rv.block.max }) }}</h5>
            <p>{{ t("svn 要求撤销前整个工作副本在同一个版本。更新一次就好。") }}</p>
            <div class="acts"><Btn variant="out" size="xs" :loading="p.updating" @click="rv.updateFirst()">{{ t("先更新") }}</Btn></div>
          </div>
        </div>
        <div v-else-if="rv.block?.kind === 'other'" class="blk warn" role="alert">
          <span class="bi"><TriangleAlert /></span>
          <div><h5>{{ t("现在不能撤销") }}</h5><p>{{ rv.block.reason }}</p></div>
        </div>

        <div class="mg-sec">{{ t("要撤销的提交") }}<span class="ct">{{ multi ? t("{n} 个提交，按从新到旧的顺序依次撤销", { n: p.revs.length }) : p.pre ? t("{n} 个文件", { n: infos[0]?.files ?? 0 }) : "" }}</span></div>
        <template v-if="p.prePhase === 'loading' || p.prePhase === 'idle'">
          <div class="revs" aria-hidden="true">
            <div v-for="i in Math.min(p.revs.length, 3)" :key="i" class="rvr"><span class="node" /><Skeleton :w="36" /><Skeleton :w="`${[70, 54, 62][i - 1]}%`" /><Skeleton class="soft" :w="64" :h="10" /></div>
          </div>
        </template>
        <div v-else-if="p.prePhase === 'error'" class="note red" role="alert">
          <CircleAlert class="ic" /><span>{{ t("没能检查这些提交。") }}<span class="mono selectable" style="display: block; margin-top: 2px; font-size: 11px; overflow-wrap: anywhere">{{ p.preError }}</span><Btn variant="out" size="xs" style="margin-top: 6px" @click="rv.loadPrecheck()">{{ t("重试") }}</Btn></span>
        </div>
        <div v-else :class="['revs', { dim: !!rv.block && rv.block.kind !== 'other' }]" role="list" :aria-label="t('要撤销的提交')">
          <div v-for="r in infos" :key="r.revision" class="rvr" role="listitem">
            <span class="node" />
            <span class="rn">r{{ r.revision }}</span><span class="rm">{{ r.summary }}</span>
            <span class="rw"><b>{{ r.author }}</b><span>{{ monthDay(r.date) }}</span></span>
          </div>
        </div>
        <div class="mg-cmd"><span>{{ t("将执行") }}</span><span class="mono">{{ rv.command }}</span></div>
        <div v-if="p.prePhase === 'ready' && !rv.block" class="mg-pass">
          <span class="pc"><CircleCheck />{{ t("没有本地改动") }}</span>
          <span class="pc"><CircleCheck />{{ t("都在 r{rev}，没有混合版本", { rev: p.pre?.max_rev ?? "" }) }}</span>
        </div>
        <div class="note info"><Info class="ic" /><span>{{ t("撤销前时光机会先存一份。提交前随时可以退回到操作之前。") }}</span></div>
      </div>
    </Transition>

    <template #footer>
      <template v-if="p.step === 'preview'">
        <span />
        <span class="pk-acts">
          <Btn variant="out" @click="p.step = 'form'">{{ t("返回") }}</Btn>
          <Btn variant="primary" :disabled="!rv.canRun || p.pvPhase !== 'ready'" @click="rv.run()"><Undo2 class="ic" />{{ doneLabel }}</Btn>
        </span>
      </template>
      <template v-else>
        <Btn variant="out" :disabled="!rv.canRun" @click="rv.openPreview()"><Eye class="ic" />{{ t("预览改动") }}</Btn>
        <span class="pk-acts">
          <Btn variant="out" @click="rv.close()">{{ t("取消") }}</Btn>
          <Btn variant="primary" :disabled="!rv.canRun" @click="rv.run()"><Undo2 class="ic" />{{ doneLabel }}</Btn>
        </span>
      </template>
    </template>
  </PrecommitModal>
</template>
