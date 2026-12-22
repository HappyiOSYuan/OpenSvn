<script setup lang="ts">
import { Copy, Upload } from "lucide-vue-next";
import { computed } from "vue";
import { useCommitStore } from "../../stores/commit";
import { useToastStore } from "../../stores/toast";
import { isActive, useTransferStore, type XfSession } from "../../stores/transfer";
import { copyText } from "../../utils/clipboard";
import { warningText } from "../../utils/postCommit";
import CopyBtn from "../server/CopyBtn.vue";
import { fmtDur, fmtLeft, fmtPair, fmtSpeed, fmtTotal, midTrunc, num } from "../../utils/transfer";
import "../../styles/transfer.css";

/** 提交页就地：右侧说明栏底部的「提交」按钮换成进度卡（handoff 3.1 / 4）。 */
const props = defineProps<{ session: XfSession }>();
const emit = defineEmits<{ next: []; again: [] }>();
const tf = useTransferStore();
const toast = useToastStore();

const cs = useCommitStore();
const post = computed(() => cs.postCommit[props.session.id]);
const v = computed(() => tf.calc(props.session));
const ph = computed(() => props.session.phase);
const running = computed(() => isActive(props.session));
const step = computed(() => ({ prep: 0, upload: 1, write: 2 } as Record<string, number>)[ph.value] ?? 1);
const label = computed(() => {
  const s = props.session;
  if (ph.value === "prep") return s.scanN ? `准备中，比对 ${num(s.scanN)} / ${num(s.rows.length || s.filesTotal || 0)}` : "准备中";
  if (ph.value === "write") return "正在写入版本库";
  return `正在上传 ${num(v.value.curN)} / ${num(v.value.total)}`;
});
const barCls = computed(() => (ph.value === "prep" ? "ind" : ph.value === "write" ? "wait" : ""));
const cur = computed(() => v.value.cur?.path ?? props.session.curPath);
const leftText = computed(() => fmtLeft(v.value.left));

async function copyRev() {
  const r = props.session.revision;
  if (!r) return;
  await copyText(`r${r}`);
  toast.success(`已复制 r${r}`);
}
</script>

<template>
  <div v-if="ph === 'cancelled'" class="xf-pc">
    <div class="xf-pc-h"><b>已取消，版本库没有变化</b></div>
    <div class="xf-pc-b"><button type="button" class="xf-btn pri sm" @click="emit('again')"><Upload />重新提交</button></div>
  </div>
  <div v-else-if="ph === 'done'" class="xf-pc">
    <div class="xf-pc-h"><b>已提交</b><span class="ok">r{{ session.revision }}</span></div>
    <div class="xf-bar ok" style="--p: 1"><i /></div>
    <div class="xf-pc-r"><span>{{ num(v.total || session.rows.length) }} 个文件{{ session.bytesTotal !== null ? `，约 ${fmtTotal(session.bytesTotal)}` : "" }}</span><span>用时 {{ fmtDur(v.elapsed) }}</span></div>
    <div v-if="post?.server_message" class="xf-srv">
      <div class="xf-srv-h"><b>来自服务器的提示</b><CopyBtn :text="post.server_message" title="复制提示" /></div>
      <div class="xf-srv-t selectable">{{ post.server_message }}</div>
    </div>
    <div v-if="post?.post_commit_warning" class="xf-srv warn">
      <div class="xf-srv-h"><b>提交已经成功，但提交后钩子报错了</b><CopyBtn :text="post.post_commit_warning" title="复制原文" /></div>
      <div class="xf-srv-t selectable">{{ warningText(post.post_commit_warning) }}</div>
    </div>
    <div class="xf-pc-b">
      <button type="button" class="xf-btn out sm" @click="copyRev"><Copy />复制版本号</button>
      <button type="button" class="xf-btn pri sm" @click="emit('next')">写下一条</button>
    </div>
  </div>
  <div v-else-if="ph === 'fail'" class="xf-pc warn">
    <div class="xf-pc-h"><b style="color: var(--text-danger)">提交没有完成</b></div>
    <div class="xf-pc-t" style="color: var(--text-danger)">{{ session.error || "连接中断" }}。提交是原子的，这次什么都没写进版本库。</div>
    <div class="xf-pc-b"><button type="button" class="xf-btn pri sm" @click="emit('again')">回到提交说明</button></div>
  </div>
  <div v-else-if="session.confirm" class="xf-pc warn">
    <div class="xf-pc-h"><b style="color: var(--text-warning)">取消这次提交？</b></div>
    <div class="xf-pc-t">已经上传的部分不会生效。提交是原子的，版本库里不会出现只提交了一半的版本。</div>
    <div class="xf-pc-b">
      <button type="button" class="xf-btn out sm" @click="tf.keep(session.id)">继续提交</button>
      <button type="button" class="xf-btn red sm" @click="tf.doCancel(session.id)">取消提交</button>
    </div>
  </div>
  <div v-else class="xf-pc">
    <div class="xf-mini"><i v-for="k in 4" :key="k" :class="{ done: k - 1 < step, now: k - 1 === step }" /></div>
    <div class="xf-pc-h"><b>{{ label }}</b><span>{{ ph === "prep" ? "" : Math.floor(v.pct * 100) + "%" }}</span></div>
    <div :class="['xf-bar', barCls]" :style="{ '--p': v.pct.toFixed(4) }"><i /></div>
    <template v-if="ph === 'upload'">
      <div class="xf-pc-r"><span class="fn">{{ midTrunc(cur, 30) }}</span><span v-if="v.hasBytes">{{ leftText }}</span></div>
      <div v-if="v.hasBytes" class="xf-pc-r"><span>约 {{ fmtPair(v.bytes, session.bytesTotal ?? 0) }}</span><span>{{ v.speed ? `约 ${fmtSpeed(v.speed)}` : "正在估算" }}</span></div>
    </template>
    <div class="xf-pc-b"><button type="button" class="xf-btn red-soft sm" :disabled="ph === 'write' || session.cancelling || !running" @click="tf.askCancel(session.id)">取消提交</button></div>
  </div>
</template>
