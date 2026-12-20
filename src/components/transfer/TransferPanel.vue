<script setup lang="ts">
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
    if (ph.value === "done") return { tone: "ok", icon: CircleCheck, title: `已提交 ${rev(x.revision)}`, sub: "" };
    if (ph.value === "fail") return { tone: "err", icon: CircleAlert, title: "提交没有完成", sub: "" };
    return { tone: "", icon: Upload, title: `提交 ${num(n)} 个文件到 ${x.branch || "当前分支"}`, sub: "" };
  }
  const cf = c.value.conf;
  if (ph.value === "done") return { tone: cf ? "warn" : "ok", icon: cf ? TriangleAlert : CircleCheck, title: cf ? `已更新到 ${rev(x.revision)}，${cf} 个文件有冲突` : `已更新到 ${rev(x.revision)}`, sub: "" };
  if (ph.value === "stopped") return { tone: "warn", icon: Pause, title: `更新已停止：${x.stopAt} / ${n} 个已更新`, sub: "" };
  if (ph.value === "fail") return { tone: "err", icon: CircleAlert, title: "更新没有完成", sub: "" };
  const target = x.toRev ? ` 到 ${rev(x.toRev)}` : "";
  return { tone: "", icon: ArrowDownToLine, title: ph.value === "scan" ? "更新到最新" : `更新 ${num(n)} 个文件${target}`, sub: "" };
});
const range = computed(() => (s.value?.fromRev && s.value.toRev ? `${rev(s.value.fromRev)} 到 ${rev(s.value.toRev)}` : ""));
const subStopped = computed(() => (s.value && s.value.toRev && s.value.fromRev ? `工作副本现在一部分是 ${rev(s.value.toRev)}，一部分还是 ${rev(s.value.fromRev)}` : "工作副本现在一部分是新版本，一部分还是旧版本"));

// ---- steps ----
const stepNames = computed(() => (cm.value ? ["准备", "上传", "写入版本库", "完成"] : ["比对", "下载并写入", "完成"]));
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
const leftText = computed(() => fmtLeft(v.value?.left ?? null).replace("剩余", "").trim());
const totalN = computed(() => v.value?.total || s.value?.rows.length || 0);

// ---- toolbar ----
const OPTS: [typeof filter.value, string][] = [
  ["all", "全部"],
  ["done", "已完成"],
  ["rest", "剩余"],
  ["bad", "有问题"],
];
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
  await copyText(`r${s.value.revision}`);
  toast.success(`已复制 r${s.value.revision}`);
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
    toast.error("没有找到这次更新的快照");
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
const noteEst = computed(() => (sized.value && ph.value !== "scan" ? "svn 只传改了的部分，这里的字节数按文件大小估算，所以写「约」" : ph.value === "scan" ? "比对完才能估算要多久，比对时可以随时停止" : "文件太多，没去取每个文件的大小，进度按文件个数算"));
</script>

<template>
  <Transition name="xf-pn">
    <div v-if="open && s && v" :class="['xf-panel', { inset }]" role="dialog" aria-label="传输详情" @keydown.esc.stop="close">
      <!-- header -->
      <div class="xf-h">
        <span :class="['xf-ti', head.tone]"><component :is="head.icon" /></span>
        <div class="xf-tt">
          <h2>{{ head.title }}</h2>
          <p>
            <template v-if="ph === 'stopped'"><span>{{ s.wcName }}</span><span>{{ subStopped }}</span></template>
            <template v-else-if="cm && running">
              <span>{{ s.wcName }}</span><span v-if="s.subtitle" class="mono">“{{ s.subtitle }}”</span>
            </template>
            <template v-else>
              <GitBranch v-if="s.branch" /><span v-if="s.branch" class="mono">{{ s.branch }}</span><span>{{ s.wcName }}</span><span v-if="!cm && range" class="mono">{{ range }}</span>
            </template>
          </p>
        </div>
        <button type="button" class="xf-btn ic ghost" title="收起到状态舱" aria-label="收起到状态舱" @click="close"><ChevronDown /></button>
      </div>

      <!-- summary -->
      <div class="xf-sum">
        <div :class="['xf-pct', { word: ph === 'prep' || ph === 'scan' || ph === 'done', ok: ph === 'done' && !c.conf }]">
          <template v-if="ph === 'prep'">准备中</template>
          <template v-else-if="ph === 'scan'">比对中</template>
          <template v-else-if="ph === 'done'">{{ rev(s.revision) }}</template>
          <template v-else-if="ph === 'write'">100<small>%</small></template>
          <template v-else-if="ph === 'stopped'">{{ totalN ? Math.floor((s.stopAt / totalN) * 100) : 0 }}<small>%</small></template>
          <template v-else>{{ pctNum }}<small>%</small></template>
        </div>

        <dl v-if="ph === 'prep'" class="xf-dl c3">
          <div><dt>比对改动</dt><dd>{{ num(s.scanN) }} <em>/ {{ num(s.rows.length || s.filesTotal || 0) }}</em></dd></div>
          <div><dt>要上传</dt><dd>{{ s.bytesTotal !== null ? `约 ${fmtTotal(s.bytesTotal)}` : "计算中" }}</dd></div>
          <div><dt>其中删除</dt><dd>{{ byAct.del }} 个</dd></div>
        </dl>
        <dl v-else-if="ph === 'scan'" class="xf-dl c2">
          <div><dt>服务器</dt><dd>{{ s.toRev ? rev(s.toRev) : "正在问" }} <em v-if="s.toRev">最新</em></dd></div>
          <div><dt>你的副本</dt><dd>{{ s.fromRev ? rev(s.fromRev) : "—" }}</dd></div>
        </dl>
        <dl v-else-if="running && ph !== 'write' && sized" class="xf-dl">
          <div><dt>文件</dt><dd>{{ num(v.curN) }} <em>/ {{ num(v.total) }}</em></dd></div>
          <div><dt>{{ cm ? "已上传" : "已下载" }}</dt><dd>约 {{ fmtPair(v.bytes, s.bytesTotal ?? 0) }}</dd></div>
          <div><dt>速度</dt><dd>{{ v.speed ? `约 ${fmtSpeed(v.speed)}` : "正在估算" }}</dd></div>
          <div><dt>剩余</dt><dd>{{ leftText }}</dd></div>
        </dl>
        <dl v-else-if="running && ph !== 'write'" class="xf-dl c3">
          <div><dt>文件</dt><dd>{{ num(v.curN) }} <em>/ {{ num(v.total) }}</em></dd></div>
          <div><dt>{{ cm ? "已上传" : "已更新" }}</dt><dd>{{ num(s.filesDone) }} 个</dd></div>
          <div><dt>冲突</dt><dd :class="{ warn: c.conf }">{{ c.conf ? `${c.conf} 个` : "没有" }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'write'" class="xf-dl c3">
          <div><dt>文件</dt><dd>{{ num(v.total) }} <em>/ {{ num(v.total) }} 已上传</em></dd></div>
          <div><dt>已上传</dt><dd>{{ s.bytesTotal !== null ? `约 ${fmtTotal(s.bytesTotal)}` : `${num(v.total)} 个` }}</dd></div>
          <div><dt>现在</dt><dd>等服务器写入</dd></div>
        </dl>
        <dl v-else-if="ph === 'done' && cm" class="xf-dl c3">
          <div><dt>文件</dt><dd>{{ num(c.all) }} 个</dd></div>
          <div><dt>上传</dt><dd>{{ s.bytesTotal !== null ? `约 ${fmtTotal(s.bytesTotal)}` : "—" }}</dd></div>
          <div><dt>用时</dt><dd>{{ elapsed }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'done'" class="xf-dl eq">
          <div><dt>改了</dt><dd>{{ byAct.mod }} 个</dd></div>
          <div><dt>新增</dt><dd>{{ byAct.add }} 个</dd></div>
          <div><dt>删除</dt><dd>{{ byAct.del }} 个</dd></div>
          <div><dt>冲突</dt><dd :class="{ warn: c.conf }">{{ c.conf }} 个</dd></div>
        </dl>
        <dl v-else-if="ph === 'stopped'" class="xf-dl c3">
          <div><dt>已更新</dt><dd>{{ num(s.stopAt) }} <em>/ {{ num(totalN) }}</em></dd></div>
          <div><dt>没更新</dt><dd>{{ num(Math.max(0, totalN - s.stopAt)) }} 个</dd></div>
          <div><dt>用时</dt><dd>{{ elapsed }}</dd></div>
        </dl>
        <dl v-else-if="ph === 'fail'" class="xf-dl c3">
          <div><dt>停在</dt><dd>第 {{ num(Math.max(1, v.curN)) }} <em>/ {{ num(v.total) }}</em> 个</dd></div>
          <div><dt>{{ cm ? "版本库" : "工作副本" }}</dt><dd>{{ cm ? "没有变化" : "已更新的保留" }}</dd></div>
          <div><dt>你的改动</dt><dd>都还在</dd></div>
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
        <span v-if="ph === 'scan'" class="hint">问完服务器才知道要更新哪些文件</span>
        <template v-else>
          <div ref="segEl" class="xf-seg">
            <span class="knob" />
            <button v-for="[k, t] in OPTS" :key="k" type="button" :class="{ on: filter === k, bad: k === 'bad' && countOf(k) > 0 }" @click="pick(k)">{{ t }}<b>{{ num(countOf(k)) }}</b></button>
          </div>
          <span class="xf-sp" />
          <Transition name="xf-fu">
            <button v-if="showFollow" type="button" class="xf-follow" @click="follow = true"><ArrowUp v-if="dir === 'up'" /><ArrowDown v-else />回到正在{{ cm ? "传" : "更新" }}的文件</button>
            <span v-else-if="running && ph !== 'write' && ph !== 'prep'" class="hint">自动跟随正在{{ cm ? "传" : "更新" }}的文件</span>
          </Transition>
        </template>
      </div>

      <TransferList :session="s" :filter="filter" :follow="follow" :skeleton="ph === 'scan'" @update:follow="follow = $event" @dir="dir = $event" />

      <!-- footer -->
      <div v-if="s.confirm" class="xf-f confirm">
        <div class="xf-note">
          <TriangleAlert />
          <span v-if="cm"><b>取消这次提交？</b>已经上传的部分不会生效。提交是原子的，版本库里不会出现只提交了一半的版本，你的改动都还在。</span>
          <span v-else><b>停止更新？</b>已经更新的 {{ done }} 个文件会保留，剩下的还是旧版本。之后可以继续更新，也可以撤销这次更新{{ s.fromRev ? `回到 ${rev(s.fromRev)}` : "" }}。</span>
        </div>
        <button type="button" class="xf-btn out" @click="tf.keep(s.id)">{{ cm ? "继续提交" : "继续更新" }}</button>
        <button type="button" class="xf-btn red" @click="tf.doCancel(s.id)">{{ cm ? "取消提交" : "停止更新" }}</button>
      </div>
      <div v-else-if="ph === 'write'" class="xf-f">
        <div class="xf-note"><Info /><span>文件都传完了，服务器正在写入新版本。这时取消不一定来得及，所以先不能取消。</span></div>
        <button type="button" class="xf-btn out" disabled>取消提交</button>
      </div>
      <div v-else-if="running" class="xf-f">
        <div class="xf-note"><Info /><span>{{ noteEst }}</span></div>
        <button type="button" class="xf-btn red-soft" :disabled="s.cancelling" @click="tf.askCancel(s.id)">{{ cm ? "取消提交" : "停止更新" }}</button>
      </div>
      <div v-else-if="ph === 'done' && cm" class="xf-f">
        <div class="xf-note"><History /><span>之后也能在命令记录里找到这次提交的清单</span></div>
        <button type="button" class="xf-btn out" @click="copyRev"><Copy />复制版本号</button>
        <button type="button" class="xf-btn pri" @click="toHistory">在历史里看 {{ rev(s.revision) }}</button>
      </div>
      <div v-else-if="ph === 'done'" class="xf-f">
        <div class="xf-note"><Archive /><span>{{ c.conf ? "更新前的版本已存进时光机，不满意可以撤销这次更新" : "更新前的版本已存进时光机" }}</span></div>
        <button type="button" class="xf-btn out" @click="undoUpdate"><Undo2 />撤销这次更新</button>
        <button v-if="c.conf" type="button" class="xf-btn warn" @click="toConflicts">去解决 {{ c.conf }} 个冲突</button>
      </div>
      <div v-else-if="ph === 'stopped'" class="xf-f">
        <div class="xf-note"><Archive /><span>已更新的 {{ s.stopAt }} 个保留着。撤销会把它们换回{{ s.fromRev ? ` ${rev(s.fromRev)}` : "旧版本" }}，继续会把剩下的 {{ Math.max(0, totalN - s.stopAt) }} 个也更新{{ s.toRev ? `到 ${rev(s.toRev)}` : "" }}。</span></div>
        <button type="button" class="xf-btn out" @click="undoUpdate"><Undo2 />撤销这次更新</button>
        <button type="button" class="xf-btn pri" @click="resume"><ArrowDownToLine />继续更新</button>
      </div>
      <div v-else-if="ph === 'fail'" class="xf-f err">
        <div class="xf-note">
          <CircleAlert />
          <span><b>{{ s.error || (cm ? "提交没有完成" : "更新没有完成") }}</b>{{ cm ? `传到第 ${Math.max(1, v.curN)} 个文件时中断。提交是原子的，这次什么都没写进版本库，可以直接重试。` : "已更新的文件保留着，可以重试。" }}</span>
        </div>
        <button type="button" class="xf-btn out" @click="showOutput">看 svn 输出</button>
        <button v-if="cm" type="button" class="xf-btn pri" @click="retry"><RotateCw />重试</button>
      </div>
      <div v-else class="xf-f" />
    </div>
  </Transition>
</template>
