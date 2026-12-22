<script setup lang="ts">
import { t } from "../../i18n";
import { ArrowDownToLine, ChevronUp, CircleAlert, GitCommitHorizontal, Info, Pause, RotateCw, TriangleAlert, Upload, X } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted } from "vue";
import { useRouter } from "vue-router";
import { useTransferStore, type XfSession } from "../../stores/transfer";
import { useUptoStore } from "../../stores/upto";
import { fmtLeft, fmtPair, fmtSpeed, midTrunc, num } from "../../utils/transfer";
import { podTall, podWidth, type PodForm } from "./podForm";

/**
 * 状态舱里的传输形态（handoff 3.2）。两行：动词 + 当前文件名（中间省略），第 N / M 个｜约字节｜速度｜剩余，
 * 底部 3px 进度条。结束后的成功和冲突结果仍由原来的结果条目显示，这里只管进行中、确认、已取消、已停止和失败。
 */
const props = defineProps<{ session: XfSession; form: PodForm }>();
const tf = useTransferStore();
const router = useRouter();
const upto = useUptoStore();

const s = computed(() => props.session);
const v = computed(() => tf.calc(s.value));
const cm = computed(() => s.value.op === "commit");
const sized = computed(() => v.value.hasBytes);
const tall = computed(() => podTall(props.form));
const width = computed(() => podWidth(props.form, s.value, sized.value));
const panelOpen = computed(() => tf.panelId === s.value.id);
const cur = computed(() => v.value.cur?.path ?? s.value.curPath);
const curName = computed(() => (cur.value ? cur.value.split("/").pop() || cur.value : ""));
const detail = computed(() => s.value.op !== "checkout");
const prog = computed(() => (props.form === "prep" || props.form === "write" ? "ind" : props.form === "run" || props.form === "inline" ? v.value.pct : null));
const leftText = computed(() => fmtLeft(v.value.left));

function toggle() {
  if (panelOpen.value) tf.closePanel();
  else tf.openPanel(s.value.id);
}
function cancel() {
  if (s.value.op === "checkout") void tf.doCancel(s.value.id);
  else tf.askCancel(s.value.id);
}
function retry() {
  if (s.value.retry) s.value.retry();
  else void router.push("/commit");
  tf.dismiss(s.value.id);
}
function resume() {
  tf.dismiss(s.value.id);
  void upto.updateLatest();
}

let timer = 0;
onMounted(() => {
  if (props.form === "cancelled") timer = window.setTimeout(() => tf.dismiss(s.value.id), 8000);
});
onBeforeUnmount(() => window.clearTimeout(timer));
</script>

<template>
  <div :class="['pod-in', 'xf-in', { one: !tall }]" :style="{ width: width + 'px' }">
    <!-- 面板收起时在状态舱里问 -->
    <template v-if="form === 'confirm'">
      <span class="xf-i warn"><TriangleAlert /></span>
      <span class="xf-pt">{{ cm ? t("取消这次提交？") : t("停止更新？") }}</span>
      <span class="xf-note" style="flex: 1">{{ cm ? t("已上传的部分不会生效") : t("已更新的 {done} 个会保留", { done: tf.counts(s).done }) }}</span>
      <span class="sep" />
      <button type="button" class="btn pg" @click="tf.keep(s.id)">{{ cm ? t("继续提交") : t("继续更新") }}</button>
      <button type="button" class="btn pr" @click="tf.doCancel(s.id)">{{ cm ? t("取消提交") : t("停止更新") }}</button>
    </template>

    <!-- 提交页就地：一行，没有详情和取消 -->
    <template v-else-if="form === 'inline'">
      <span :class="['xf-ring', { spin: s.phase === 'write' || s.phase === 'prep' }]"><GitCommitHorizontal v-if="s.phase === 'write'" /><Upload v-else /></span>
      <span class="xf-pt" style="flex: 1">
        <template v-if="s.phase === 'write'">{{ t('正在写入版本库') }}</template>
        <template v-else-if="s.phase === 'prep'">{{ t('正在准备提交') }}</template>
        <template v-else><em>{{ t('正在上传') }}</em><span class="fn">{{ midTrunc(curName, 30) }}</span></template>
      </span>
      <span class="xf-mono" style="padding-right: 10px">{{ num(v.curN) }} / {{ num(v.total || s.rows.length) }}</span>
    </template>

    <!-- 准备 / 比对 -->
    <template v-else-if="form === 'prep'">
      <span class="xf-ring spin"><Upload v-if="cm" /><ArrowDownToLine v-else /></span>
      <span class="xf-pst">
        <span class="xf-pt">{{ cm ? t("正在准备提交") : t("正在检查服务器上的变化") }}</span>
        <span class="xf-ps">
          <template v-if="cm"><span>{{ t('比对改动 {n} / {n2}', { n: num(s.scanN), n2: num(s.rows.length || s.filesTotal || 0) }) }}</span></template>
          <template v-else><span>{{ s.wcName }}</span><span v-if="s.fromRev && s.toRev">{{ t('r{fromRev} 到 r{toRev}', { fromRev: s.fromRev, toRev: s.toRev }) }}</span></template>
        </span>
      </span>
      <span class="sep" />
      <button v-if="detail" type="button" :class="['btn', 'pg', { on: panelOpen }]" @click="toggle"><ChevronUp class="xf-chev" />{{ t('详情') }}</button>
      <button type="button" class="btn ic" :title="cm ? t('取消提交') : t('停止更新')" :aria-label="cm ? t('取消提交') : t('停止更新')" @click="cancel"><X /></button>
    </template>

    <!-- 写入版本库 -->
    <template v-else-if="form === 'write'">
      <span class="xf-ring spin"><GitCommitHorizontal /></span>
      <span class="xf-pst">
        <span class="xf-pt">{{ t('正在写入版本库') }}</span>
        <span class="xf-ps"><span>{{ t('{n} 个文件已上传', { n: num(v.total) }) }}</span><span>{{ t('等服务器确认') }}</span></span>
      </span>
      <span class="sep" />
      <button v-if="detail" type="button" :class="['btn', 'pg', { on: panelOpen }]" @click="toggle"><ChevronUp class="xf-chev" />{{ t('详情') }}</button>
      <button type="button" class="btn ic" disabled :title="t('服务器正在写入，这时取消不一定来得及')" :aria-label="t('服务器正在写入，这时取消不一定来得及')"><X /></button>
    </template>

    <!-- 上传 / 更新 / 检出 -->
    <template v-else-if="form === 'run' || form === 'checkout'">
      <span class="xf-ring"><Upload v-if="cm" /><ArrowDownToLine v-else /></span>
      <span class="xf-pst">
        <span class="xf-pt"><em>{{ cm ? t("正在上传") : form === "checkout" ? t("正在检出") : t("正在更新") }}</em><span class="fn">{{ midTrunc(curName, 34) }}</span></span>
        <span class="xf-ps">
          <template v-if="form === 'checkout'"><span>{{ t('已下载 {n} 个文件', { n: num(s.filesDone) }) }}</span></template>
          <template v-else>
            <span>{{ t('第 {n} / {n2} 个', { n: num(v.curN), n2: num(v.total) }) }}</span>
            <template v-if="sized">
              <span>{{ t('约 {n}', { n: fmtPair(v.bytes, s.bytesTotal ?? 0) }) }}</span>
              <span>{{ v.speed ? t("约 {n}", { n: fmtSpeed(v.speed) }) : t("正在估算") }}</span>
              <span>{{ leftText }}</span>
            </template>
            <span v-else>{{ t('已完成 {n}%', { n: Math.floor(v.pct * 100) }) }}</span>
          </template>
        </span>
      </span>
      <span class="sep" />
      <button v-if="detail" type="button" :class="['btn', 'pg', { on: panelOpen }]" @click="toggle"><ChevronUp class="xf-chev" />{{ t('详情') }}</button>
      <button type="button" class="btn ic" :title="cm ? t('取消提交') : form === 'checkout' ? t('取消检出') : t('停止更新')" :aria-label="cm ? t('取消提交') : form === 'checkout' ? t('取消检出') : t('停止更新')" :disabled="s.cancelling" @click="cancel"><X /></button>
    </template>

    <!-- 已取消提交 -->
    <template v-else-if="form === 'cancelled'">
      <span class="xf-i pri"><Info /></span><span class="xf-pt">{{ t('已取消提交') }}</span><span class="xf-note" style="flex: 1">{{ t('版本库没有变化，改动都还在') }}</span>
      <span class="sep" /><button type="button" class="btn ic" :aria-label="t('关闭')" @click="tf.dismiss(s.id)"><X /></button>
    </template>

    <!-- 更新已停止 -->
    <template v-else-if="form === 'stopped'">
      <span class="xf-i warn"><Pause /></span><span class="xf-pt">{{ t('更新已停止') }}</span><span class="xf-note" style="flex: 1">{{ t('已更新 {n} / {n2} 个', { n: num(s.stopAt), n2: num(s.rows.length || s.filesTotal || 0) }) }}</span>
      <span class="sep" />
      <button type="button" class="btn pp" @click="resume">{{ t('继续更新') }}</button>
      <button v-if="detail" type="button" :class="['btn', 'pg', { on: panelOpen }]" @click="toggle"><ChevronUp class="xf-chev" />{{ t('详情') }}</button>
      <button type="button" class="btn ic" :aria-label="t('关闭')" @click="tf.dismiss(s.id)"><X /></button>
    </template>

    <!-- 失败 -->
    <template v-else>
      <span class="xf-i err"><CircleAlert /></span><span class="xf-pt">{{ cm ? t("提交没有完成") : t("更新没有完成") }}</span>
      <span class="xf-note" style="flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{{ cm ? t("连接中断，这次提交没有生效") : t("工作副本已更新的部分保留着") }}</span>
      <span class="sep" />
      <button v-if="cm" type="button" class="btn pp" @click="retry"><RotateCw />{{ t('重试') }}</button>
      <button v-if="detail" type="button" :class="['btn', 'pg', { on: panelOpen }]" @click="toggle"><ChevronUp class="xf-chev" />{{ t('详情') }}</button>
      <button type="button" class="btn ic" :aria-label="t('关闭')" @click="tf.dismiss(s.id)"><X /></button>
    </template>

    <div v-if="prog !== null" :class="['xf-prog', { ind: prog === 'ind' }]" :style="prog === 'ind' ? undefined : { '--p': Number(prog).toFixed(4) }"><i /></div>
  </div>
</template>
