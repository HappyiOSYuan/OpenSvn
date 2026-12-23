<script setup lang="ts">
import { T } from "../../../i18n/T";
import { CircleAlert, FileCode, FilePlus, FileWarning, History, ListChecks, TriangleAlert, Trash2 } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import * as api from "../../../api/server";
import type { HookBackup } from "../../../api/types";
import { STANDARD_HOOKS, useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import Btn from "../../ui/Btn.vue";
import Dialog from "../../ui/Dialog.vue";
import HookLogDialog from "./HookLogDialog.vue";
import { hookTitle, unreadable } from "../../../utils/hookForm";
import DiffLines from "./DiffLines.vue";
import { listText, t } from "../../../i18n";

const h = useHooksStore();
const sv = useServerStore();
const kind = computed(() => h.dlg?.kind ?? "");
const close = () => (h.dlg = null);
/** Converting saves the form first when it has something the server does not. */
const applies = computed(() => h.formDirty("pre-commit") || !h.formOf("pre-commit")?.config);
const name = computed(() => h.ed?.name ?? "");

// ---- new hook or file ----
const fresh = ref("");
const missing = computed(() => STANDARD_HOOKS.map(([n]) => n).filter((n) => !h.slot(n).exists));
const hookOf = computed(() => {
  const n = fresh.value.trim().replace(/\.(bat|ps1|cmd)$/i, "");
  return STANDARD_HOOKS.some(([s]) => s === n) ? n : "";
});
const fileName = computed(() => (hookOf.value && h.isWindows && !/\.\w+$/.test(fresh.value.trim()) ? h.fileNameOf(hookOf.value) : fresh.value.trim()));
const nameError = computed(() => {
  const n = fileName.value;
  if (!n) return "";
  if (/[/\\]|\.\./.test(n)) return t("只能是 hooks 目录里的一个文件名");
  if (h.entry(n)?.exists) return t("已经有这个文件");
  return "";
});
const hasTmpl = computed(() => !!hookOf.value && !!h.entry(`${hookOf.value}.tmpl`));
function create() {
  if (!fileName.value || nameError.value) return;
  const hook = hookOf.value;
  close();
  if (hook) void h.createHook(hook, fileName.value);
  else h.newFile(fileName.value, h.isWindows ? "@echo off\n" : "#!/bin/sh\n");
}

function reference() {
  const hook = hookOf.value;
  close();
  h.select(`${hook}.tmpl`, true);
}

// ---- a hook about to be switched on as the sample ----
const sample = computed(() => (h.dlg?.kind === "sample" ? h.dlg : null));
function useSample() {
  const run = sample.value?.run;
  close();
  run?.();
}

// ---- backups ----
const backups = ref<HookBackup[] | null>(null);
const pick = ref("");
const diff = ref<string | null>(null);
const bakError = ref("");
let seq = 0;
watch(kind, async (k) => {
  if (k === "new") fresh.value = "";
  if (k !== "backups") return;
  backups.value = null;
  pick.value = "";
  diff.value = null;
  bakError.value = "";
  try {
    backups.value = await api.hookFileBackups(sv.nodeId, sv.curRepo ?? "", name.value);
    if (backups.value[0]) await choose(backups.value[0].id);
  } catch (e) {
    bakError.value = sv.noteErr(e);
  }
});
async function choose(id: string) {
  pick.value = id;
  diff.value = null;
  const n = ++seq;
  try {
    const old = await api.hookFileRead(sv.nodeId, sv.curRepo ?? "", id);
    const p = await api.hookFilePreview(sv.nodeId, sv.curRepo ?? "", name.value, old.content ?? "");
    if (n === seq) diff.value = p.diff;
  } catch (e) {
    if (n === seq) bakError.value = sv.noteErr(e);
  }
}
const when = (c: string) => c.replace(/^(\d{4})(\d\d)(\d\d)-(\d\d)(\d\d).*$/, "$1-$2-$3 $4:$5");

const save = computed(() => (h.dlg?.kind === "savediff" ? h.dlg.preview : null));
const over = computed(() => (h.dlg?.kind === "overwrite" ? h.dlg : null));
const back = computed(() => (h.dlg?.kind === "restore" ? h.dlg : null));
const lost = computed(() => unreadable(back.value?.modified ?? []));
const overLost = computed(() => unreadable(over.value?.modified ?? []));
const askTitle = computed(() => (h.editorDirty ? t("{name} 有未保存的改动", { name: name.value }) : t("{name}有未保存的改动", { name: hookTitle(h.dirtyHook) })));
const askBody = computed(() =>
  h.ask?.closing || !h.ask?.to ? t("现在离开，刚才改的内容不会写到服务器上，会丢失。") : t("你正准备{action}。如果现在直接离开，刚才改的内容不会写到服务器上，会丢失。", { action: h.ask.to }),
);
const logHook = computed(() => (h.dlg?.kind === "log" ? h.dlg.hook : null));
</script>

<template>
  <Dialog :open="kind === 'new'" :title="t('新建钩子或脚本')" :width="480" :icon="FilePlus" @close="close">
    <div v-if="missing.length" class="field">
      <span class="label">{{ t("还没创建的标准钩子") }}</span>
      <span class="pu-g"><button v-for="m in missing" :key="m" type="button" class="hk-var" @click="fresh = m">{{ m }}</button></span>
    </div>
    <div class="field">
      <label class="label" for="hk-new">{{ t("文件名") }}</label>
      <input id="hk-new" v-model="fresh" class="input mono" spellcheck="false" data-autofocus @keydown.enter.prevent="create" />
      <span v-if="nameError" class="field-err">{{ nameError }}</span>
      <span v-else-if="h.isWindows" class="muted hk-fine">{{ t("Windows 节点上的钩子要带扩展名（.bat、.cmd），标准钩子会自动补 .bat。") }}</span>
    </div>
    <template #footer><Btn v-if="hasTmpl" variant="ghost" @click="reference">{{ t("参考 SVN 示例") }}</Btn><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :disabled="!fileName || !!nameError" @click="create">{{ t("创建") }}</Btn></template>
  </Dialog>

  <Dialog :open="!!sample" :title="t('{name} 还是原样的 SVN 示例', { name: sample?.hook ?? '' })" :width="480" :icon="TriangleAlert" danger @close="close">
    <p class="dlg-desc">{{ sample?.hook.startsWith("post-") ? t("操作能成功，但会有警告。") : t("启用后会拒绝所有提交。") }}{{ t("它要用的程序并不存在。") }}</p>
    <template #footer><Btn variant="out" data-autofocus @click="close">{{ t("取消") }}</Btn><Btn variant="red" @click="useSample">{{ t("仍然启用") }}</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'savediff'" :title="t('保存 {name}？', { name })" :width="600" :icon="ListChecks" @close="close">
    <p class="dlg-desc">{{ t("下面是保存后的变化。") }}{{ save?.exists ? t("保存前会先备份服务器上的原文件。") : t("这是一个新文件。") }}</p>
    <DiffLines v-if="save" :diff="save.diff" />
    <div v-if="save && !save.check.checkable" class="note info"><span>{{ t("没有做语法检查：{reason}", { reason: save.check.reason ?? "" }) }}</span></div>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="h.busy === 'save'" data-autofocus @click="h.write()">{{ t("确认保存") }}</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'conflict'" :title="t('服务器上的 {name} 已被别人改过', { name })" :width="520" :icon="FileWarning" danger @close="close">
    <p class="dlg-desc">{{ t("在你打开之后，服务器上的文件变了。为避免静默覆盖别人的修改，请选择处理方式。覆盖之前会先备份服务器上的版本。") }}</p>
    <template #footer>
      <Btn variant="out" @click="close">{{ t("取消") }}</Btn>
      <Btn variant="out" @click="h.reloadFile()">{{ t("重新载入") }}</Btn>
      <Btn variant="red" :loading="h.busy === 'save'" @click="h.overwrite()">{{ t("覆盖") }}</Btn>
    </template>
  </Dialog>

  <Dialog :open="kind === 'backups'" :title="t('回滚 {name}', { name })" :width="600" :icon="History" @close="close">
    <p class="dlg-desc">{{ t("备份和原文件在同一个 hooks 目录。回滚前会先备份现在的内容。") }}</p>
    <div v-if="bakError" class="note red"><CircleAlert class="ic" /><span>{{ bakError }}</span></div>
    <p v-else-if="!backups" class="dlg-desc">{{ t("正在读取备份") }}</p>
    <p v-else-if="!backups.length" class="dlg-desc">{{ t("还没有备份。保存过一次之后这里才有。") }}</p>
    <template v-else>
      <div class="hk-baks" role="listbox" :aria-label="t('备份')">
        <button v-for="b in backups" :key="b.id" type="button" role="option" :aria-selected="pick === b.id" :class="['hk-bak', { on: pick === b.id }]" @click="choose(b.id)"><span class="hk-num">{{ when(b.created) }}</span><span class="mono ell">{{ b.id }}</span></button>
      </div>
      <DiffLines v-if="diff !== null" :diff="diff" />
    </template>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :disabled="!pick || diff === null" @click="h.restore(pick)">{{ t("回滚到此版本") }}</Btn></template>
  </Dialog>

  <Dialog :open="!!back" :title="t('恢复为表单管理？')" :width="480" :icon="TriangleAlert" danger @close="close">
    <p class="dlg-desc"><T k="会用表单里的设置覆盖手动改过的内容，覆盖前先备份。涉及的文件：{files}。"><template #files><span class="mono">{{ listText(back?.modified ?? []) }}</span></template></T></p>
    <div v-for="x in lost" :key="x.file" class="note warn" data-lost><TriangleAlert class="ic" /><span>{{ x.guard ? t("{part}读不出来，恢复后需要重新设置。", { part: x.part }) : t("{part}读不出来，恢复后变回默认。", { part: x.part }) }}</span></div>
    <template #footer><Btn variant="out" data-autofocus @click="close">{{ t("取消") }}</Btn><Btn variant="red" :loading="h.busy === 'form'" @click="back && h.doRestore(back.hook)">{{ t("备份并恢复") }}</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'overwrite'" :title="t('覆盖手动改过的脚本？')" :width="480" :icon="TriangleAlert" danger @close="close">
    <p class="dlg-desc"><T k="这些文件被手动改过：{files}。继续会用 OpenSvn 生成的内容覆盖（或删除）它们，覆盖前先备份。"><template #files><span class="mono">{{ listText(over?.modified ?? []) }}</span></template></T></p>
    <div v-for="x in overLost" :key="x.file" class="note warn"><TriangleAlert class="ic" /><span>{{ x.guard ? t("{part}读不出来，应用后需要重新设置。", { part: x.part }) : t("{part}读不出来，会按表单里现在的内容写入。", { part: x.part }) }}</span></div>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="red" @click="over?.run()">{{ t("备份并覆盖") }}</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'convert'" :title="t('转为直接编辑脚本？')" :width="520" :icon="FileCode" @close="close">
    <p class="dlg-desc"><T k="前 4 条提交拦截模板的参数会写入 {script} 和它的配置文件，随后打开代码编辑器由你修改脚本。"><template #script><span class="mono">{{ h.rulesScript }}</span></template></T></p>
    <p v-if="applies" class="dlg-desc">{{ t("你在表单里的改动会先应用到服务器，立即生效。") }}</p>
    <div class="note warn"><TriangleAlert class="ic" /><span>{{ t("保存你改过的脚本后，前 4 条模板的表单会停用，不会覆盖你的脚本。想改回来时点「恢复为模板管理」，会先备份你的脚本。管理员合并检查不受影响。") }}</span></div>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" data-autofocus @click="h.convert()">{{ applies ? t("应用并打开脚本") : t("转换并打开") }}</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'rulesRemove'" :title="t('卸载提交拦截规则？')" :width="440" :icon="Trash2" danger @close="close">
    <p class="dlg-desc">{{ t("提交规范和目录规则都关掉了，这等于卸载：删除规则脚本和配置。原有脚本不受影响。") }}</p>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="red" :loading="h.busy === 'form'" @click="h.removeRules()">{{ t("卸载") }}</Btn></template>
  </Dialog>

  <HookLogDialog :hook="logHook" @close="close" />

  <Dialog :open="!!h.ask" :title="askTitle" :width="480" :icon="TriangleAlert" @close="h.answer('stay')">
    <p class="dlg-desc">{{ askBody }}</p>
    <template #footer>
      <Btn variant="out" data-autofocus @click="h.answer('stay')">{{ h.ask?.closing ? t("继续编辑") : t("留在当前") }}</Btn>
      <Btn variant="out" @click="h.answer('discard')">{{ h.ask?.closing ? t("不保存并关闭") : t("不保存并切换") }}</Btn>
      <Btn variant="primary" @click="h.answer('save')">{{ h.ask?.closing ? t("保存并关闭") : t("保存并切换") }}</Btn>
    </template>
  </Dialog>
</template>
