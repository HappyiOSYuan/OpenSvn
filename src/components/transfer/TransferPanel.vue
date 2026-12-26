<script setup lang="ts">
import { T } from "../../i18n/T";
import { t } from "../../i18n";
import {
  Archive,
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  Check,
  ChevronDown,
  CircleAlert,
  CircleCheck,
  Copy,
  GitBranch,
  History,
  Info,
  Pause,
  RotateCw,
  TriangleAlert,
  Undo2,
  Upload,
  X,
} from "lucide-vue-next";
import { computed, nextTick, onMounted, onUpdated, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { snapshotList } from "../../api/svn";
import { useCmdlogStore } from "../../stores/cmdlog";
import { usePodStore } from "../../stores/pod";
import { useToastStore } from "../../stores/toast";
import { useTmStore } from "../../stores/timemachine";
import { isActive, useTransferStore, type XfSession } from "../../stores/transfer";
import { useUptoStore } from "../../stores/upto";
import { copyText } from "../../utils/clipboard";
import { fmtDur, fmtLeft, fmtPair, fmtSpeed, fmtTotal, num } from "../../utils/transfer";
import TransferList from "./TransferList.vue";
import "../../styles/transfer.css";

/**
 * 传输详情面板（handoff 3.3 / 4）：从状态舱向上长出来。总进度、阶段、文件清单、取消确认，
 * 结束后原地变成结果。所有数字来自 transfer store，这里只排版。
 */
const tf = useTransferStore();
const pod = usePodStore();
const router = useRouter();
const tm = useTmStore();
const upto = useUptoStore();
const toast = useToastStore();
const cmdlog = useCmdlogStore();

const s = computed<XfSession | null>(() => tf.panel);
const open = computed(() => !!s.value);

const filter = ref<"all" | "done" | "rest" | "bad">("all");
const follow = ref(true);
const dir = ref<"up" | "down" | "in">("in");
watch(
  () => s.value?.id,
  () => {
    filter.value = s.value && s.value.phase === "done" && s.value.conflicts.length ? "bad" : "all";
    follow.value = true;
  },
  { immediate: true },
);
// A finished update with conflicts shows the problems first.
watch(
  () => s.value?.phase,
  (p) => {
    if (p === "done" && s.value && s.value.conflicts.length) filter.value = "bad";
    if (p === "done" || p === "fail" || p === "stopped") follow.value = true;
  },
);

const v = computed(() => (s.value ? tf.calc(s.value) : null));
const c = computed(() => (s.value ? tf.counts(s.value) : { all: 0, done: 0, conf: 0, fail: 0, rest: 0, bad: 0 }));
const cm = computed(() => s.value?.op === "commit");
const ph = computed(() => s.value?.phase ?? "run");
const running = computed(() => !!s.value && isActive(s.value));
const sized = computed(() => !!v.value?.hasBytes);
const rev = (r: number | null) => (r ? `r${r}` : "");

// ---- header ----
const head = computed(() => {
  const x = s.value;
  if (!x) return { tone: "", icon: Upload, title: "", sub: "" };
  const n = x.rows.length || x.filesTotal || 0;
  if (cm.value) {
    if (ph.value === "done") return { tone: "ok", icon: CircleCheck, title: t("已提交 {n}", { n: rev(x.revision) }), sub: "" };
    if (ph.value === "fail") return { tone: "err", icon: CircleAlert, title: t("提交没有完成"), sub: "" };
    return { tone: "", icon: Upload, title: t("提交 {n} 个文件到 {branch}", { n: num(n), branch: x.branch || t("当前分支") }), sub: "" };
  }
  const cf = c.value.conf;
  if (ph.value === "done") return { tone: cf ? "warn" : "ok", icon: cf ? TriangleAlert : CircleCheck, title: cf ? t("已更新到 {n}，{cf} 个文件有冲突", { n: rev(x.revision), cf }) : t("已更新到 {n}", { n: rev(x.revision) }), sub: "" };
  if (ph.value === "stopped") return { tone: "warn", icon: Pause, title: t("更新已停止：{stopAt} / {n} 个已更新", { stopAt: x.stopAt, n }), sub: "" };
  if (ph.value === "fail") return { tone: "err", icon: CircleAlert, title: t("更新没有完成"), sub: "" };
  const target = x.toRev ? t(" 到 {n}", { n: rev(x.toRev) }) : "";
  return { tone: "", icon: ArrowDownToLine, title: ph.value === "scan" ? t("更新到最新") : t("更新 {n} 个文件{target}", { n: num(n), target }), sub: "" };
});
const range = computed(() => (s.value?.fromRev && s.value.toRev ? t("{n} 到 {n2}", { n: rev(s.value.fromRev), n2: rev(s.value.toRev) }) : ""));
const subStopped = computed(() => (s.value && s.value.toRev && s.value.fromRev ? t("工作副本现在一部分是 {n}，一部分还是 {n2}", { n: rev(s.value.toRev), n2: rev(s.value.fromRev) }) : t("工作副本现在一部分是新版本，一部分还是旧版本")));

// ---- steps ----
const stepNames = computed(() => (cm.value ? [t("准备"), t("上传"), t("写入版本库"), t("完成")] : [t("比对"), t("下载并写入"), t("完成")]));
const at = computed(() => {
  const m = cm.value ? { prep: 0, upload: 1, write: 2, done: 4, fail: 1, cancelled: 1, scan: 0, run: 1, stopped: 1 } : { scan: 0, run: 1, done: 3, stopped: 1, fail: 1, prep: 0, upload: 1, write: 2, cancelled: 1 };
  return (m as Record<string, number>)[ph.value] ?? 1;
});
function stepCls(i: number): string {
  const a = at.value;
  let cls = i < a ? "done" : i === a ? "now" : "";
  if (i === a && ph.value === "fail") cls = "fail";
  if (i === a && ph.value === "stopped") cls = "stop";
  if (i === stepNames.value.length - 1 && a >= stepNames.value.length - 1 && ph.value === "done") cls = "done";
  return cls;
}

// ---- summary ----
const pctNum = computed(() => Math.floor((v.value?.pct ?? 0) * 100));
const elapsed = computed(() => fmtDur(v.value?.elapsed ?? 0));
const byAct = computed(() => {
  void tf.tick;
  const r = { mod: 0, add: 0, del: 0, delRows: 0 };
  for (const x of s.value?.rows ?? []) {
    if (x.act === "A") r.add++;
    else if (x.act === "D") r.del++;
    else r.mod++;
  }
  r.delRows = r.del;
  return r;
});
const leftText = computed(() => fmtLeft(v.value?.left ?? null, true));
const totalN = computed(() => v.value?.total || s.value?.rows.length || 0);

// ---- toolbar ----
const OPTS = computed<[typeof filter.value, string][]>(() => [
  ["all", t("全部")],
  ["done", t("已完成")],
  ["rest", t("剩余")],
  ["bad", t("有问题")],
]);
const countOf = (k: string) => (k === "all" ? c.value.all : k === "done" ? c.value.done : k === "rest" ? c.value.rest : c.value.bad);
const segEl = ref<HTMLElement | null>(null);
function placeKnob() {
  const seg = segEl.value;
  if (!seg) return;
  const on = seg.querySelector<HTMLElement>("button.on");
  const kn = seg.querySelector<HTMLElement>(".knob");
  if (!kn) return;
  if (on) {
    kn.style.left = on.offsetLeft + "px";
    kn.style.width = on.offsetWidth + "px";
  } else kn.style.width = "0";
}
onMounted(placeKnob);
onUpdated(placeKnob);
watch(open, async () => {
  await nextTick();
  placeKnob();
});
function pick(k: typeof filter.value) {
  filter.value = k;
  follow.value = true;
}
const showFollow = computed(() => !follow.value && running.value && filter.value !== "done");

// ---- footer ----
const done = computed(() => c.value.done);
async function copyRev() {
  if (!s.value?.revision) return;
  const revision = s.value.revision;
  await copyText(`r${revision}`);
  toast.success(() => t("已复制 r{revision}", { revision }));
}
function toHistory() {
  tf.closePanel();
  void router.push("/history");
}
function toConflicts() {
  tf.closePanel();
  void router.push("/conflict");
}
async function undoUpdate() {
  const x = s.value;
  if (!x) return;
  let id = x.snapshotId;
  if (!id && x.wcPath) {
    try {
      id = (await snapshotList(x.wcPath)).find((sn) => sn.kind === "update" && sn.undoable)?.id ?? null;
    } catch {
      id = null;
    }
  }
  if (!id) {
    toast.error(() => t("没有找到这次更新的快照"));
    return;
  }
  tf.closePanel();
  void tm.openDrawer({ snapId: id, step: "undo" });
}
function resume() {
  tf.closePanel();
  void upto.updateLatest();
}
function retry() {
  const x = s.value;
  if (!x) return;
  tf.closePanel();
  if (x.retry) x.retry();
  else void router.push("/commit");
}
function showOutput() {
  tf.closePanel();
  void cmdlog.openLatestFailed();
}
function close() {
  tf.closePanel();
}
const inset = computed(() => pod.page === "commit");
const noteEst = computed(() => (sized.value && ph.value !== "scan" ? t("svn 只传改了的部分，这里的字节数按文件大小估算，所以写「约」") : ph.value === "scan" ? t("比对完才能估算要多久，比对时可以随时停止") : t("文件太多，没去取每个文件的大小，进度按文件个数算")));
</script>

<template>
  <Transition name="xf-pn">
    <div v-if="open && s && v" :class="['xf-panel', { inset }]" role="dialog" :aria-label="t('传输详情')" @keydown.esc.stop="close">
      <!-- header -->
      <div class="xf-h">
        <span :class="['xf-ti', head.tone]"><component :is="head.icon" /></span>
        <div class="xf-tt">
          <h2>{{ head.title }}</h2>
          <p>
            <template v-if="ph === 'stopped'"><span>{{ s.wcName }}</span><span>{{ subStopped }}</span></template>
            <template v-else-if="cm && running">
              <span>{{ s.wcName }}</span><span v-if="s.subtitle" class="mono">{{ t('“{subtitle}”', { subtitle: s.subtitle }) }}</span>
            </template>
            <template v-else>
              <GitBranch v-if="s.branch" /><span v-if="s.branch" class="mono">{{ s.branch }}</span><span>{{ s.wcName }}</span><span v-if="!cm && range" class="mono">{{ range }}</span>
            </template>
          </p>
        </div>
        <button type="button" class="xf-btn ic ghost" :title="t('收起到状态舱')" :aria-label="t('收起到状态舱')" @click="close"><ChevronDown /></button>
      </div>

      <!-- summary -->
      <div class="xf-sum">
        <div :class="['xf-pct', { word: ph === 'prep' || ph === 'scan' || ph === 'done', ok: ph === 'done' && !c.conf }]">
          <template v-if="ph === 'prep'">{{ t('准备中') }}</template>
          <template v-else-if="ph === 'scan'">{{ t('比对中') }}</template>
          <template v-else-if="ph === 'done'">{{ rev(s.revision) }}</template>
          <template v-else-if="ph === 'write'">100<small>%</small></template>
          <template v-else-if="ph === 'stopped'">{{ totalN ? Math.floor((s.stopAt / totalN) * 100) : 0 }}<small>%</small></template>
          <template v-else>{{ pctNum }}<small>%</small></template>
        </div>

        <dl v-if="ph === 'prep'" class="xf-dl c3">
          <div><dt>{{ t('比对改动') }}</dt><dd>{{ num(s.scanN) }} <em>/ {{ num(s.rows.length || s.filesTotal || 0) }}</em></dd></div>
          <div><dt>{{ t('要上传') }}</dt><dd>{{ s.bytesTotal !== null ? t("约 {n}", { n: fmtTotal(s.bytesTotal) }) : t("计算中") }}</dd></div>
          <div><dt>{{ t('其中删除') }}</dt><dd>{{ t('{del} 个', { del: byAct.del }) }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'scan'" class="xf-dl c2">
          <div><dt>{{ t('服务器') }}</dt><dd>{{ s.toRev ? rev(s.toRev) : t("正在问") }} <em v-if="s.toRev">{{ t('最新') }}</em></dd></div>
          <div><dt>{{ t('你的副本') }}</dt><dd>{{ s.fromRev ? rev(s.fromRev) : "—" }}</dd></div>
        </dl>
        <dl v-else-if="running && ph !== 'write' && sized" class="xf-dl">
          <div><dt>{{ t('文件') }}</dt><dd>{{ num(v.curN) }} <em>/ {{ num(v.total) }}</em></dd></div>
          <div><dt>{{ cm ? t("已上传") : t("已下载") }}</dt><dd>{{ t('约 {n}', { n: fmtPair(v.bytes, s.bytesTotal ?? 0) }) }}</dd></div>
          <div><dt>{{ t('速度') }}</dt><dd>{{ v.speed ? t("约 {n}", { n: fmtSpeed(v.speed) }) : t("正在估算") }}</dd></div>
          <div><dt>{{ t('剩余') }}</dt><dd>{{ leftText }}</dd></div>
        </dl>
        <dl v-else-if="running && ph !== 'write'" class="xf-dl c3">
          <div><dt>{{ t('文件') }}</dt><dd>{{ num(v.curN) }} <em>/ {{ num(v.total) }}</em></dd></div>
          <div><dt>{{ cm ? t("已上传") : t("已更新") }}</dt><dd>{{ t('{n} 个', { n: num(s.filesDone) }) }}</dd></div>
          <div><dt>{{ t('冲突') }}</dt><dd :class="{ warn: c.conf }">{{ c.conf ? t("{conf} 个", { conf: c.conf }) : t("没有") }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'write'" class="xf-dl c3">
          <div><dt>{{ t('文件') }}</dt><dd>{{ num(v.total) }} <em>{{ t('/ {n} 已上传', { n: num(v.total) }) }}</em></dd></div>
          <div><dt>{{ t('已上传') }}</dt><dd>{{ s.bytesTotal !== null ? t("约 {n}", { n: fmtTotal(s.bytesTotal) }) : t("{n} 个", { n: num(v.total) }) }}</dd></div>
          <div><dt>{{ t('现在') }}</dt><dd>{{ t('等服务器写入') }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'done' && cm" class="xf-dl c3">
          <div><dt>{{ t('文件') }}</dt><dd>{{ t('{n} 个', { n: num(c.all) }) }}</dd></div>
          <div><dt>{{ t('上传') }}</dt><dd>{{ s.bytesTotal !== null ? t("约 {n}", { n: fmtTotal(s.bytesTotal) }) : "—" }}</dd></div>
          <div><dt>{{ t('用时') }}</dt><dd>{{ elapsed }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'done'" class="xf-dl eq">
          <div><dt>{{ t('改了') }}</dt><dd>{{ t('{mod} 个', { mod: byAct.mod }) }}</dd></div>
          <div><dt>{{ t('新增') }}</dt><dd>{{ t('{add} 个', { add: byAct.add }) }}</dd></div>
          <div><dt>{{ t('删除', { ctx: 'status' }) }}</dt><dd>{{ t('{del} 个', { del: byAct.del }) }}</dd></div>
          <div><dt>{{ t('冲突') }}</dt><dd :class="{ warn: c.conf }">{{ t('{conf} 个', { conf: c.conf }) }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'stopped'" class="xf-dl c3">
          <div><dt>{{ t('已更新') }}</dt><dd>{{ num(s.stopAt) }} <em>/ {{ num(totalN) }}</em></dd></div>
          <div><dt>{{ t('没更新') }}</dt><dd>{{ t('{n} 个', { n: num(Math.max(0, totalN - s.stopAt)) }) }}</dd></div>
          <div><dt>{{ t('用时') }}</dt><dd>{{ elapsed }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'fail'" class="xf-dl c3">
          <div><dt>{{ t('停在') }}</dt><dd><T k="第 {cur} {total} 个"><template #cur>{{ num(Math.max(1, v.curN)) }}</template><template #total><em>/ {{ num(v.total) }}</em></template></T></dd></div>
          <div><dt>{{ cm ? t("版本库") : t("工作副本") }}</dt><dd>{{ cm ? t("没有变化") : t("已更新的保留") }}</dd></div>
          <div><dt>{{ t('你的改动') }}</dt><dd>{{ t('都还在') }}</dd></div>
        </dl>
        <div v-else />

        <div
          :class="['xf-bar', { ind: ph === 'prep' || ph === 'scan', wait: ph === 'write', ok: ph === 'done' && !c.conf, warn: (ph === 'done' && c.conf > 0) || ph === 'stopped', err: ph === 'fail' }]"
          :style="{ '--p': (ph === 'done' ? 1 : ph === 'stopped' && totalN ? s.stopAt / totalN : v.pct).toFixed(4) }"
        ><i /></div>
      </div>

      <!-- steps -->
      <div class="xf-steps">
        <template v-for="(nm, i) in stepNames" :key="nm">
          <span v-if="i" :class="['xf-link', { done: i <= at }]" />
          <span :class="['xf-step', stepCls(i)]">
            <b><Check v-if="stepCls(i) === 'done'" /><X v-else-if="stepCls(i) === 'fail'" /><Pause v-else-if="stepCls(i) === 'stop'" /></b>{{ nm }}
          </span>
        </template>
      </div>

      <!-- toolbar -->
      <div class="xf-tb">
        <span v-if="ph === 'scan'" class="hint">{{ t('问完服务器才知道要更新哪些文件') }}</span>
        <template v-else>
          <div ref="segEl" class="xf-seg">
            <span class="knob" />
            <button v-for="[k, label] in OPTS" :key="k" type="button" :class="{ on: filter === k, bad: k === 'bad' && countOf(k) > 0 }" @click="pick(k)">{{ label }}<b>{{ num(countOf(k)) }}</b></button>
          </div>
          <span class="xf-sp" />
          <Transition name="xf-fu">
            <button v-if="showFollow" type="button" class="xf-follow" @click="follow = true"><ArrowUp v-if="dir === 'up'" /><ArrowDown v-else />{{ cm ? t("回到正在传的文件") : t("回到正在更新的文件") }}</button>
            <span v-else-if="running && ph !== 'write' && ph !== 'prep'" class="hint">{{ cm ? t("自动跟随正在传的文件") : t("自动跟随正在更新的文件") }}</span>
          </Transition>
        </template>
      </div>

      <TransferList :session="s" :filter="filter" :follow="follow" :skeleton="ph === 'scan'" @update:follow="follow = $event" @dir="dir = $event" />

      <!-- footer -->
      <div v-if="s.confirm" class="xf-f confirm">
        <div class="xf-note">
          <TriangleAlert />
          <span v-if="cm"><b>{{ t('取消这次提交？') }}</b>{{ t('已经上传的部分不会生效。提交是原子的，版本库里不会出现只提交了一半的版本，你的改动都还在。') }}</span>
          <span v-else><b>{{ t('停止更新？') }}</b>{{ s.fromRev ? t("已经更新的 {n} 个文件会保留，剩下的还是旧版本。之后可以继续更新，也可以撤销这次更新回到 {rev}。", { n: done, rev: rev(s.fromRev) }) : t("已经更新的 {n} 个文件会保留，剩下的还是旧版本。之后可以继续更新，也可以撤销这次更新。", { n: done }) }}</span>
        </div>
        <button type="button" class="xf-btn out" @click="tf.keep(s.id)">{{ cm ? t("继续提交") : t("继续更新") }}</button>
        <button type="button" class="xf-btn red" @click="tf.doCancel(s.id)">{{ cm ? t("取消提交") : t("停止更新") }}</button>
      </div>
      <div v-else-if="ph === 'write'" class="xf-f">
        <div class="xf-note"><Info /><span>{{ t('文件都传完了，服务器正在写入新版本。这时取消不一定来得及，所以先不能取消。') }}</span></div>
        <button type="button" class="xf-btn out" disabled>{{ t('取消提交') }}</button>
      </div>
      <div v-else-if="running" class="xf-f">
        <div class="xf-note"><Info /><span>{{ noteEst }}</span></div>
        <button type="button" class="xf-btn red-soft" :disabled="s.cancelling" @click="tf.askCancel(s.id)">{{ cm ? t("取消提交") : t("停止更新") }}</button>
      </div>
      <div v-else-if="ph === 'done' && cm" class="xf-f">
        <div class="xf-note"><History /><span>{{ t('之后也能在命令记录里找到这次提交的清单') }}</span></div>
        <button type="button" class="xf-btn out" @click="copyRev"><Copy />{{ t('复制版本号') }}</button>
        <button type="button" class="xf-btn pri" @click="toHistory">{{ t('在历史里看 {n}', { n: rev(s.revision) }) }}</button>
      </div>
      <div v-else-if="ph === 'done'" class="xf-f">
        <div class="xf-note"><Archive /><span>{{ c.conf ? t("更新前的版本已存进时光机，不满意可以撤销这次更新") : t("更新前的版本已存进时光机") }}</span></div>
        <button type="button" class="xf-btn out" @click="undoUpdate"><Undo2 />{{ t('撤销这次更新') }}</button>
        <button v-if="c.conf" type="button" class="xf-btn warn" @click="toConflicts">{{ t('去解决 {conf} 个冲突', { conf: c.conf }) }}</button>
      </div>
      <div v-else-if="ph === 'stopped'" class="xf-f">
        <div class="xf-note"><Archive /><span>{{ t('已更新的 {n} 个保留着。撤销会把它们换回{from}，继续会把剩下的 {rest} 个也更新{to}。', { n: s.stopAt, from: s.fromRev ? ` ${rev(s.fromRev)}` : t("旧版本"), rest: Math.max(0, totalN - s.stopAt), to: s.toRev ? t("到 {n}", { n: rev(s.toRev) }) : "" }) }}</span></div>
        <button type="button" class="xf-btn out" @click="undoUpdate"><Undo2 />{{ t('撤销这次更新') }}</button>
        <button type="button" class="xf-btn pri" @click="resume"><ArrowDownToLine />{{ t('继续更新') }}</button>
      </div>
      <div v-else-if="ph === 'fail'" class="xf-f err">
        <div class="xf-note">
          <CircleAlert />
          <span><b>{{ s.error || (cm ? t("提交没有完成") : t("更新没有完成")) }}</b>{{ cm ? t("传到第 {n} 个文件时中断。提交是原子的，这次什么都没写进版本库，可以直接重试。", { n: Math.max(1, v.curN) }) : t("已更新的文件保留着，可以重试。") }}</span>
        </div>
        <button type="button" class="xf-btn out" @click="showOutput">{{ t('看 svn 输出') }}</button>
        <button v-if="cm" type="button" class="xf-btn pri" @click="retry"><RotateCw />{{ t('重试') }}</button>
      </div>
      <div v-else class="xf-f" />
    </div>
  </Transition>
</template>
