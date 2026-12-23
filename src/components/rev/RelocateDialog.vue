<script setup lang="ts">
import { T } from "../../i18n/T";
import { t } from "../../i18n";
import { CircleAlert, CircleCheck, Info, Server, TriangleAlert } from "lucide-vue-next";
import { nextTick, ref, watch } from "vue";
import { useRelocateStore } from "../../stores/relocate";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Dialog from "../ui/Dialog.vue";
import "../../styles/aftercommit.css";

/** 服务器地址变了（after-commit handoff 6.2，540 宽）：原地址、新地址、校验结果、同一台服务器上的其他工作副本。 */
const rl = useRelocateStore();
const d = rl.dlg;
const input = ref<HTMLInputElement | null>(null);
watch(
  () => d.open,
  async (o) => {
    if (!o) return;
    await nextTick();
    input.value?.focus();
    input.value?.setSelectionRange(input.value.value.length, input.value.value.length);
  },
);
const short = (u: string) => (u.length > 12 ? `${u.slice(0, 8)}…` : u);
const pathOf = (u: string) => {
  try {
    return decodeURIComponent(new URL(u).pathname);
  } catch {
    return u;
  }
};
function lastSeg(u: string) {
  return pathOf(u).replace(/\/+$/, "").split("/").pop() ?? "";
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Enter" && rl.canRun) {
    e.preventDefault();
    void rl.run();
  }
}
</script>

<template>
  <Dialog :open="d.open" :title="t('修改服务器地址')" :width="540" :icon="Server" @close="rl.close()">
    <p class="dlg-desc" style="margin: 0">{{ t("只改工作副本记下的服务器地址，不会改动任何文件，也不用重新检出。") }}</p>
    <div class="rl-f"><label>{{ t("原地址") }}</label><div class="rl-old mono ell" :title="rl.oldUrl">{{ rl.oldUrl }}</div></div>
    <div class="rl-f">
      <label for="rl-new">{{ t("新地址") }}</label>
      <div :class="['ac-in', { err: d.phase === 'mismatch' }]"><input id="rl-new" ref="input" v-model="d.text" class="mono" autocomplete="off" spellcheck="false" :aria-label="t('新地址')" :aria-invalid="d.phase === 'mismatch'" @keydown="onKey" /></div>
    </div>
    <div class="rl-hint"><T k="一般只改前面的服务器部分，{path} 保持不变。"><template #path><span class="mono">{{ pathOf(rl.oldUrl) }}</span></template></T></div>

    <div v-if="d.phase === 'idle'" class="rl-st idle"><Info />{{ t("改成新地址后，OpenSvn 会先连上去确认是不是同一个仓库。") }}</div>
    <div v-else-if="d.phase === 'checking'" class="rl-st" role="status"><Info />{{ t("正在连接新地址，确认是不是同一个仓库…") }}</div>
    <template v-else-if="d.phase === 'ok' && d.check">
      <div class="rl-st ok" role="status">
        <span class="pc"><CircleCheck />{{ t("能连上") }}</span><span class="pc"><CircleCheck />{{ t("是同一个仓库") }}</span><span v-if="d.check.path_matches" class="pc"><CircleCheck />{{ t("{name} 在新地址上存在", { name: lastSeg(rl.oldUrl) }) }}</span>
      </div>
      <div class="rl-uuid"><T k="仓库编号 {uuid}，和原来的一致"><template #uuid><span class="mono">{{ d.check.new_uuid }}</span></template></T></div>
      <template v-if="d.check.others.length">
        <div class="mg-sec rl-oth">{{ t("同一台服务器上的其他工作副本") }}</div>
        <div class="rl-ol">
          <div v-for="o in d.check.others" :key="o.path" :class="['rl-o', { off: !o.uuid_match }]" @click="o.uuid_match && rl.togglePick(o.path)">
            <Checkbox :model-value="d.picked.includes(o.path)" :disabled="!o.uuid_match" @click.stop @update:model-value="rl.togglePick(o.path)" />
            <span class="t"><b>{{ o.name }}</b><span class="mono ell">{{ o.path }}</span></span>
            <span v-if="o.uuid_match" class="tag add sm">{{ t("同一个仓库") }}</span>
            <span v-else class="tag conf sm">{{ t("不是同一个仓库") }}</span>
          </div>
        </div>
      </template>
      <div class="mg-cmd"><span>{{ t("将执行") }}</span><span class="mono">svn relocate {{ rl.oldUrl }} {{ d.text.trim() }}</span></div>
    </template>
    <div v-else-if="d.phase === 'mismatch'" class="note red" role="alert">
      <CircleAlert class="ic" />
      <span>
        {{ t("这个地址上是另一个仓库，不能改过去。") }}<template v-if="d.check"><T k="新地址的仓库编号是 {new}，原来的是 {old}。"><template #new><span class="mono">{{ short(d.check.new_uuid) }}</span></template><template #old><span class="mono">{{ short(d.check.old_uuid) }}</span></template></T></template><T k="检查一下路径：现在填的是 {new}，原来是 {old}。"><template #new><b>{{ lastSeg(d.text.trim()) }}</b></template><template #old><b>{{ lastSeg(rl.oldUrl) }}</b></template></T>
      </span>
    </div>
    <div v-else class="note warn" role="alert">
      <TriangleAlert class="ic" />
      <span>{{ t("连不上新地址。检查地址和网络；如果新服务器要登录，连上时会让你输入账号。") }}<span class="mono selectable raw-in">{{ d.error }}</span></span>
    </div>
    <template #footer>
      <Btn variant="out" :disabled="d.busy" @click="rl.close()">{{ t("取消") }}</Btn>
      <Btn variant="primary" :loading="d.busy" :disabled="!rl.canRun" @click="rl.run()">{{ d.phase === "checking" ? t('正在确认…') : d.busy ? t('正在改地址…') : rl.count > 1 ? t('改为新地址（{n} 个工作副本）', { n: rl.count }) : t('改为新地址') }}</Btn>
    </template>
  </Dialog>
</template>
