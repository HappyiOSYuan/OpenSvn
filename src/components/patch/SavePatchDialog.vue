<script setup lang="ts">
import { t, listText } from "../../i18n";
import { Check, CircleAlert, FileDown, Info, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import { useNarrow } from "../../composables/useNarrow";
import { usePatchStore } from "../../stores/patch";
import { splitPath } from "../../utils/wc";
import PrecommitModal from "../commit/PrecommitModal.vue";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Skeleton from "../ui/Skeleton.vue";
import "../../styles/branch.css";
import "../../styles/precommit.css";
import "../../styles/aftercommit.css";
import "../../styles/diffplus.css";

/** 保存为补丁（diff-plus handoff 4.2）：写进补丁的、写不进的、密钥提醒、命令。 */
const pt = usePatchStore();
const s = pt.save;
const narrow = useNarrow();

const title = computed(() => (s.kind === "rev" ? t("把 {label} 保存为补丁", { label: s.label }) : s.kind === "cmp" ? t("把这次比较保存为补丁") : t("保存为补丁")));
const files = computed(() => s.data?.files ?? []);
/** One line per reason; more than two files read "N 个文件". */
const skipped = computed(() => {
  const m = new Map<string, string[]>();
  for (const k of s.data?.skipped ?? []) m.set(k.message, [...(m.get(k.message) ?? []), k.path]);
  return [...m].map(([text, paths]) => ({ text, who: paths.length > 2 ? t("{n} 个文件", { n: paths.length }) : listText(paths.map((p) => splitPath(p).name)) }));
});
const secret = computed(() => pt.secretHit);
const pick = computed(() => s.kind === "wc");
</script>

<template>
  <PrecommitModal :open="s.open" :title="title" :sub="s.desc" tone="info" :width="narrow ? 520 : 560" :narrow="narrow" :body-max="narrow ? 380 : 520" closable @close="pt.closeSave()">
    <template #icon><FileDown class="ic" /></template>
    <div class="mgs-b sp-b">
      <template v-if="s.phase === 'loading' || s.phase === 'idle'">
        <div class="mg-sec">{{ t('写进补丁的') }}</div>
        <div class="dry" aria-hidden="true"><div v-for="i in 4" :key="i" class="fr"><Skeleton shape="sq" /><Skeleton :w="`${[52, 66, 44, 58][i - 1]}%`" /><Skeleton class="soft mg-sk-r" :w="36" :h="10" /></div></div>
      </template>
      <div v-else-if="s.phase === 'error'" class="note red" role="alert">
        <CircleAlert class="ic" /><span>{{ t('没能读出改动。') }}<span class="mono selectable sp-raw">{{ s.error }}</span></span>
      </div>
      <template v-else>
        <div class="mg-sec">{{ t('写进补丁的') }}<span class="ct">{{ t('{n} 个文件', { n: pt.checkedFiles.length }) }} <b class="sp-add">+{{ pt.totals.added }}</b> <b class="sp-del">−{{ pt.totals.removed }}</b></span></div>
        <div class="dry sp-files" role="list">
          <div v-for="f in files" :key="f.path" class="fr sp-fr" role="listitem" :title="f.path">
            <button v-if="pick" type="button" class="sp-cb" role="checkbox" :aria-checked="s.checked.includes(f.path)" :aria-label="t('写进补丁：{path}', { path: f.path })" @click="pt.toggleFile(f.path)"><span :class="['cb', { on: s.checked.includes(f.path) }]"><Check v-if="s.checked.includes(f.path)" class="ic" /></span></button>
            <span :class="['badge', f.status === 'added' ? 'A' : f.status === 'deleted' ? 'D' : 'M']">{{ f.status === "added" ? "A" : f.status === "deleted" ? "D" : "M" }}</span>
            <span class="ell mono">{{ splitPath(f.path).name }}</span>
            <span class="sp-dir ell mono">&lrm;{{ splitPath(f.path).dir }}&lrm;</span>
            <span v-if="f.props" class="tag neu sm">{{ t('属性') }}</span>
            <span class="sp-n mono"><b class="sp-add">+{{ f.added }}</b> <b class="sp-del">−{{ f.removed }}</b></span>
          </div>
        </div>
        <template v-if="skipped.length">
          <div class="mg-sec">{{ t('写不进补丁的') }}<span class="ct">{{ t('{n} 个', { n: s.data!.skipped.length }) }}</span></div>
          <div class="dry sp-skip">
            <div v-for="k in skipped" :key="k.text" class="fr sp-sk"><Info class="ic sm" /><span>{{ k.text }}</span><span class="why2 ell">{{ k.who }}</span></div>
          </div>
        </template>
        <div v-if="secret" class="note warn" role="alert">
          <TriangleAlert class="ic" />
          <span><b>{{ secret.rule ? t("{name} 第 {line} 行像是密钥（{rule}）。", { name: splitPath(secret.file).name, line: secret.line ?? "", rule: secret.rule }) : t("{name} 第 {line} 行像是密钥。", { name: splitPath(secret.file).name, line: secret.line ?? "" }) }}</b>{{ t('补丁是明文，发出去之前确认一下，或者取消勾选这个文件。') }}</span>
        </div>
        <div class="sp-git"><Checkbox v-model="s.git" :label="t('用 git 格式')" /><span class="sp-gs">{{ t('包含改名和属性时更完整，git apply 也认得') }}</span></div>
        <div v-if="pt.optsOn" class="note info"><Info class="ic" /><span>{{ t('补丁里是完整的改动，不受「忽略空白差异」影响。') }}</span></div>
        <div class="mg-cmd"><span>{{ t('将执行') }}</span><span class="mono">{{ pt.saveCommand }}</span></div>
        <div v-if="s.saveError" class="note red" role="alert"><CircleAlert class="ic" /><span>{{ t('没能保存。') }}<span class="mono selectable sp-raw">{{ s.saveError }}</span></span></div>
      </template>
    </div>
    <template #footer>
      <span class="sp-next">{{ t('下一步选保存位置') }}</span>
      <span class="pk-acts">
        <Btn variant="out" data-autofocus @click="pt.closeSave()">{{ t('取消') }}</Btn>
        <Btn variant="primary" :disabled="!pt.canSave" :loading="s.saving" @click="pt.runSave()"><FileDown class="ic" />{{ t('存为…') }}</Btn>
      </span>
    </template>
  </PrecommitModal>
</template>
