<script setup lang="ts">
import { sentences } from "./sentences";
import { CalendarClock, ChevronRight, CircleAlert, CircleCheck, Clock, FileCode, FileText, Folder, History, Info, Lock, LoaderCircle, Play, RefreshCw, Square, TriangleAlert } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useScheduleStore } from "../../stores/schedule";
import { useServerStore } from "../../stores/server";
import type { SchedulePlan } from "../../api/types";
import { duration, localOffset, localOfWall, offsetSecs, zoneTime } from "../../utils/dump";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import CopyBtn from "./CopyBtn.vue";
import ErrNote from "./ErrNote.vue";
import "../../styles/dump.css";
import { t } from "../../i18n";

/** 由服务器执行的定时备份（SSH 节点）：状态、设置、上次结果。 */
const emit = defineEmits<{ client: [] }>();
const sv = useServerStore();
const sched = useScheduleStore();
const node = computed(() => sv.nodeId);
const s = computed(() => sched.of(node.value));
const st = computed(() => s.value.status);
const run = computed(() => s.value.run);
const blocked = computed(() => !!st.value && (!st.value.cron.available || !st.value.cron.allowed));

const base = computed<SchedulePlan>(() => {
  const x = st.value;
  if (x?.installed && x.time) return { time: x.time, weekdays: x.weekdays, keep: x.keep ?? 7 };
  const n = sv.node?.schedule;
  return { time: n?.enabled ? n.time : "03:00", weekdays: n?.enabled ? (n.weekdays ?? []) : [], keep: n?.keep ?? 7 };
});
const plan = computed(() => s.value.draft ?? base.value);
const dirty = computed(() => !!st.value?.installed && !!s.value.draft && JSON.stringify(s.value.draft) !== JSON.stringify(base.value));
const edit = (p: Partial<SchedulePlan>) => sched.patch(node.value, { draft: { ...plan.value, ...p } });
const WEEK = computed<[number, string, string][]>(() => [
  [1, t("一", { ctx: "weekday" }), t("周一")],
  [2, t("二", { ctx: "weekday" }), t("周二")],
  [3, t("三", { ctx: "weekday" }), t("周三")],
  [4, t("四", { ctx: "weekday" }), t("周四")],
  [5, t("五", { ctx: "weekday" }), t("周五")],
  [6, t("六", { ctx: "weekday" }), t("周六")],
  [0, t("日", { ctx: "weekday" }), t("周日")],
]);
function toggleDay(d: number) {
  const cur = plan.value.weekdays;
  const next = cur.includes(d) ? cur.filter((x) => x !== d) : [...cur, d].sort((a, b) => a - b);
  if (next.length) edit({ weekdays: next.length === 7 ? [] : next });
}
const KEEP = [
  { value: "7", get label() { return t("7 份"); } },
  { value: "14", get label() { return t("14 份"); } },
  { value: "30", get label() { return t("30 份"); } },
  { value: "0", get label() { return t("全部"); } },
];
const FREQ = [
  { value: "day", get label() { return t("每天"); } },
  { value: "week", get label() { return t("每周"); } },
];
const off = computed(() => offsetSecs(st.value?.timezone.offset ?? "+0000"));
const zone = computed(() => (st.value ? `${st.value.timezone.name} ${st.value.timezone.offset}` : ""));
const at = (t: number) => zoneTime(t, st.value!.timezone.now, off.value);
const here = (t: number) => zoneTime(t, st.value!.timezone.now, localOffset());
const nextText = computed(() => {
  const n = st.value?.next_run;
  return n ? t("下次运行：{server}（服务器时间），相当于你电脑上的{local}。", { server: at(n), local: here(n) }) : "";
});
const last = computed(() => st.value?.last_run ?? null);
const bad = computed(() => last.value?.repos.filter((r) => !r.ok).length ?? 0);
const lastText = computed(() => {
  const l = last.value;
  if (!l) return t("还没有运行过。");
  const took = l.finished ? t("，总耗时 {time}", { time: duration(l.finished - l.started) }) : "";
  return t("上次运行：{at}{manual}{took}。", { at: at(l.started), manual: l.trigger === "manual" ? t("（手动试跑）") : "", took });
});

type Kind = "run" | "nocron" | "denied" | "busy" | "running" | "runfail" | "stale" | "none" | "stopped" | "fatal" | "cut" | "missed" | "partial" | "unknown" | "ok";
const kind = computed<Kind>(() => {
  const x = st.value;
  if (run.value) return "run";
  if (!x) return "none";
  if (!x.cron.available) return "nocron";
  if (!x.cron.allowed) return "denied";
  if (s.value.runError?.kind === "server_busy") return "busy";
  if (x.running) return "running";
  if (s.value.runError) return "runfail";
  if (!x.installed) return "none";
  if (x.stale) return "stale";
  if (x.cron.daemon === "stopped") return "stopped";
  if (last.value?.error) return "fatal";
  if (last.value && last.value.finished === null) return "cut";
  if (x.missed) return "missed";
  if (bad.value) return "partial";
  if (x.cron.daemon === "unknown") return "unknown";
  return "ok";
});
const TONE: Record<Kind, string> = { run: "info", nocron: "red", denied: "red", busy: "warn", running: "warn", runfail: "red", stale: "warn", none: "", stopped: "red", fatal: "red", cut: "warn", missed: "warn", partial: "red", unknown: "warn", ok: "ok" };
const ICONS: Record<Kind, unknown> = { run: LoaderCircle, nocron: CircleAlert, denied: Lock, busy: Lock, running: Lock, runfail: CircleAlert, stale: TriangleAlert, none: CalendarClock, stopped: CircleAlert, fatal: CircleAlert, cut: TriangleAlert, missed: Clock, partial: CircleAlert, unknown: Info, ok: CircleCheck };
const TITLE = computed<Record<Kind, string>>(() => ({
  run: run.value?.cancelling ? t("正在取消试跑") : t("正在服务器上试跑定时备份"),
  nocron: t("这台服务器上没有安装定时任务服务（crontab）"),
  denied: t("当前 SSH 账号 {user} 没有权限使用定时任务（crontab）", { user: sv.node?.user ?? "" }),
  busy: t("无法开始试跑：服务器上已有另一个备份正在进行"),
  running: t("服务器上正有一个备份在进行"),
  runfail: t("试跑没有完成"),
  stale: t("服务器上的定时备份需要更新"),
  none: t("尚未在服务器上安装定时任务"),
  stopped: t("服务器的 cron 服务没有在运行"),
  fatal: t("上次自动备份没有完成"),
  cut: t("上次运行异常中断，没有写下结束时间"),
  missed: t("预定时间已过，但没有找到运行记录"),
  partial: t("上次备份有 {bad} 个仓库失败（{ok} 个成功）", { bad: bad.value, ok: (last.value?.repos.length ?? 0) - bad.value }),
  unknown: t("定时任务已写入，但无法确认服务器的 cron 服务是否在运行"),
  ok: t("服务器定时备份已启用"),
}));
const text = computed<string>(() => {
  const x = st.value;
  switch (kind.value) {
    case "run":
      return sentences(run.value?.repo ? t("当前正在备份 {repo}。", { repo: run.value.repo }) : "", t("离开此页面后会在底部状态舱继续显示进度。"));
    case "nocron":
      return sentences(t("无法由服务器自行按时备份。请让服务器管理员安装 cron 服务后再试，或切回「由这台电脑执行」。"), x?.cron.reason ?? "");
    case "denied":
      return t("服务器返回「{reason}」。请联系服务器管理员放行，或切回「由这台电脑执行」。", { reason: x?.cron.reason ?? "" });
    case "busy":
      return t("{error}。请等当前备份结束后再试。", { error: s.value.runError?.message ?? "" });
    case "running":
      return x?.running_repo ? t("定时任务或别人发起的备份正在运行，当前仓库 {repo}。", { repo: x.running_repo }) : t("定时任务或别人发起的备份正在运行。");
    case "runfail":
      return s.value.runError?.message ?? "";
    case "stale":
      return t("{reasons}。更新前仍按旧设置执行。", { reasons: x?.stale_reasons.join(t("；")) ?? "" });
    case "none":
      return t("安装后由服务器按时自动备份「{node}」的全部仓库，关掉 OpenSvn 也会继续执行。安装前可以查看将写入的脚本和定时任务（crontab）改动。", { node: sv.node?.name ?? "" });
    case "stopped":
      return t("定时任务已经写入 crontab，但到点不会执行。需要服务器管理员启动 cron 服务后再重新检查。");
    case "fatal":
      return sentences(`${last.value?.error}${t("。")}`.trim(), lastText.value, nextText.value);
    case "cut":
      return sentences(lastText.value, t("服务器可能在备份途中关机或进程被强行结束。"), nextText.value);
    case "missed":
      return t("按计划应在{when}（服务器时间）运行，但没有运行记录。可能是服务器当时已关机、cron 服务未启动，或定时任务被他人修改。", { when: x?.missed_at ? at(x.missed_at) : t("此前") });
    case "unknown":
      return sentences(t("当前账号查不到 cron 服务的状态。"), nextText.value, t("建议先点「试跑一次」确认脚本工作正常。"), lastText.value);
    default:
      return `${nextText.value}${lastText.value}`;
  }
});
const pct = computed(() => (run.value?.total ? Math.min(100, Math.floor((run.value.done / run.value.total) * 100)) : null));

const open = ref(false);
const filter = ref<"all" | "fail" | "ok">("all");
const query = ref("");
watch(
  () => [node.value, last.value?.started],
  () => {
    open.value = bad.value > 0;
    filter.value = "all";
    query.value = "";
  },
  { immediate: true },
);
const shown = computed(() => {
  const q = query.value.trim().toLowerCase();
  return (last.value?.repos ?? []).filter(
    (r) => (filter.value === "all" || r.ok === (filter.value === "ok")) && (!q || r.repo.toLowerCase().includes(q) || (r.error ?? "").toLowerCase().includes(q)),
  );
});
const FILTERS = computed(() => [
  { value: "all" as const, label: t("全部 {n}", { n: last.value?.repos.length ?? 0 }) },
  { value: "fail" as const, label: t("失败 {n}", { n: bad.value }) },
  { value: "ok" as const, label: t("成功 {n}", { n: (last.value?.repos.length ?? 0) - bad.value }) },
]);
const dialog = (k: "preview" | "log" | "disable") => (sched.dlg = { node: node.value, kind: k });
const testRun = () => void sched.start(node.value, sv.curRepo ?? "", sv.repos.length);
const reload = () => {
  sched.patch(node.value, { runError: null });
  void sched.load(node.value);
};
</script>

<template>
  <div class="ds-body" data-sched>
    <div :class="['ds-banner', TONE[kind]]" :data-state="kind" role="status">
      <span class="sb-ic"><component :is="ICONS[kind]" :class="{ spin: kind === 'run' }" /></span>
      <div class="sb-t">
        <b>{{ TITLE[kind] }}</b>
        <p>{{ text }}</p>
        <div v-if="kind === 'run'" class="ds-prog">
          <div v-if="pct !== null" class="prog-meta"><span>{{ t("已完成 {done} / {total} 个仓库", { done: run!.done, total: run!.total }) }}</span><span>{{ pct }}%</span></div>
          <div :class="['prog-track', { ind: pct === null }]"><div class="prog-fill" :style="{ width: `${pct ?? 30}%` }" /></div>
        </div>
      </div>
      <div class="sb-acts">
        <Btn v-if="kind === 'run'" variant="red-soft" size="sm" :disabled="run!.cancelling" @click="sched.cancel(node)"><Square class="ic sm" />{{ t("取消试跑") }}</Btn>
        <template v-else-if="blocked">
          <Btn variant="out" size="sm" @click="emit('client')">{{ t("切回由这台电脑执行") }}</Btn>
          <Btn variant="out" size="sm" :loading="s.loading" @click="reload"><RefreshCw class="ic sm" />{{ t("重新检测") }}</Btn>
        </template>
        <Btn v-else-if="!st?.installed && kind === 'none'" variant="primary" size="sm" @click="dialog('preview')"><FileCode class="ic sm inv" />{{ t("预览改动并安装…") }}</Btn>
        <template v-else>
          <Btn v-if="kind === 'stale'" variant="primary" size="sm" @click="dialog('preview')"><RefreshCw class="ic sm inv" />{{ t("预览改动并更新…") }}</Btn>
          <Btn v-if="st?.installed && kind !== 'stale' && kind !== 'running'" variant="out" size="sm" @click="testRun"><Play class="ic sm" />{{ t("试跑一次") }}</Btn>
          <Btn variant="out" size="sm" :loading="s.loading" @click="reload"><RefreshCw class="ic sm" />{{ t("重新检查") }}</Btn>
          <Btn variant="out" size="sm" @click="dialog('log')"><FileText class="ic sm" />{{ t("看日志") }}</Btn>
          <Btn v-if="st?.installed" variant="red-soft" size="sm" @click="dialog('disable')">{{ t("停用…") }}</Btn>
        </template>
      </div>
    </div>

    <div v-if="!blocked" class="ds-cfg">
      <div class="bk-set">
        <div>
          <div class="l"><Folder class="ic sm" />{{ t("服务器备份目录") }}</div>
          <slot name="dir" />
          <div class="sub">{{ t("每个仓库一个子目录，每份备份是仓库的完整副本。") }}</div>
        </div>
        <div>
          <div class="l"><CalendarClock class="ic sm" />{{ t("服务器执行时间（{offset}）", { offset: st?.timezone.offset ?? "" }) }}</div>
          <div class="v">
            <Seg :model-value="plan.weekdays.length ? 'week' : 'day'" :options="FREQ" @update:model-value="(v) => edit({ weekdays: v === 'day' ? [] : [1] })" />
            <input class="input mono" style="width: 92px; height: 28px" type="time" :value="plan.time" :aria-label="t('服务器备份时间')" @change="(e) => (e.target as HTMLInputElement).value && edit({ time: (e.target as HTMLInputElement).value })" />
          </div>
          <div v-if="plan.weekdays.length" class="v" style="margin-top: 6px"><span class="wk" role="group" :aria-label="t('星期')"><button v-for="[d, l, full] in WEEK" :key="d" type="button" :class="{ on: plan.weekdays.includes(d) }" :aria-pressed="plan.weekdays.includes(d)" :title="full" @click="toggleDay(d)">{{ l }}</button></span></div>
          <div class="sub">{{ t("按服务器时区执行，相当于你电脑上的{time}。", { time: localOfWall(plan.time, off) }) }}</div>
        </div>
        <div>
          <div class="l"><History class="ic sm" />{{ t("每个仓库保留份数") }}</div>
          <div class="v"><Seg :model-value="String(plan.keep)" :options="KEEP" @update:model-value="(v) => edit({ keep: Number(v) })" /></div>
          <div class="sub">{{ t("超出的从最早的开始删。手动备份不计入，不会被自动删。") }}</div>
        </div>
      </div>
      <div class="ds-foot">
        <span v-if="st">{{ t("服务器当前时间 {time}（{zone}）", { time: st.timezone.now_text, zone }) }}</span>
        <span>{{ t("写入登录账号 {user} 的定时任务（crontab），不需要管理员权限。安装后由服务器执行，这台电脑不再自动定时备份。", { user: sv.node?.user ?? "" }) }}</span>
        <template v-if="dirty">
          <span class="sp" />
          <span class="tag warn">{{ t("设置已改，尚未同步") }}</span>
          <Btn variant="out" size="xs" @click="sched.patch(node, { draft: null })">{{ t("放弃") }}</Btn>
          <Btn variant="primary" size="xs" @click="dialog('preview')">{{ t("预览并更新…") }}</Btn>
        </template>
      </div>
    </div>

    <ErrNote v-if="s.runError && kind === 'runfail'" :title="t('服务器的原话')" :text="s.runError.message" />

    <div v-if="st?.installed && !run && last?.repos.length" class="run-res">
      <button type="button" class="run-res-head" :aria-expanded="open" @click="open = !open">
        <ChevronRight :class="['ic', { open }]" />
        <b>{{ t("上次运行结果（{at}）", { at: at(last.started) }) }}</b>
        <span v-if="bad" class="tag err">{{ t("{n} 个失败", { n: bad }) }}</span>
        <span v-else class="tag neu">{{ t("{n} 个仓库全部成功", { n: last.repos.length }) }}</span>
      </button>
      <template v-if="open">
        <div class="run-res-bar">
          <Seg v-model="filter" :options="FILTERS" />
          <input v-model="query" class="input" type="search" :placeholder="t('搜索仓库名或失败原因')" :aria-label="t('搜索仓库名或失败原因')" />
        </div>
        <div class="run-res-list">
          <div v-for="r in shown" :key="r.repo" class="run-res-row">
            <div><span :class="['tag', r.ok ? 'neu' : 'err']">{{ r.ok ? t("成功") : t("失败") }}</span><b :title="r.repo">{{ r.repo }}</b></div>
            <div v-if="!r.ok" class="ds-raw"><span class="ds-text">{{ r.error }}</span><CopyBtn :text="r.error ?? ''" :title="t('复制原因')" /></div>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
