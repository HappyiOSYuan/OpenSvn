<script setup lang="ts">
import { FileCode, FileText, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import * as api from "../../api/server";
import { toCommandError } from "../../api/svn";
import type { SchedulePlan, SchedulePreview } from "../../api/types";
import { useScheduleStore } from "../../stores/schedule";
import { useServerStore } from "../../stores/server";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import CopyBtn from "./CopyBtn.vue";
import ErrNote from "./ErrNote.vue";
import "../../styles/dump.css";

/** 服务器定时备份：安装 / 更新前预览、日志、停用确认。 */
const sv = useServerStore();
const sched = useScheduleStore();
const d = computed(() => sched.dlg);
const kind = computed(() => d.value?.kind ?? null);
const status = computed(() => (d.value ? sched.of(d.value.node).status : null));
const close = () => (sched.dlg = null);
watch(() => sv.nodeId, close);

const preview = ref<SchedulePreview | null>(null);
const log = ref("");
const err = ref("");
const busy = ref(false);
const tab = ref<"cron" | "script" | "conf">("cron");
const onlyFail = ref(false);
const query = ref("");
let plan: SchedulePlan | null = null;
let seq = 0;

function planFor(node: string): SchedulePlan {
  const s = sched.of(node);
  if (s.draft) return s.draft;
  const x = s.status;
  if (x?.installed && x.time) return { time: x.time, weekdays: x.weekdays, keep: x.keep ?? 7 };
  const n = sv.node?.schedule;
  return { time: n?.enabled ? n.time : "03:00", weekdays: n?.enabled ? (n.weekdays ?? []) : [], keep: n?.keep ?? 7 };
}
watch(d, async (x) => {
  const n = ++seq;
  err.value = "";
  busy.value = false;
  preview.value = null;
  log.value = "";
  tab.value = "cron";
  onlyFail.value = false;
  query.value = "";
  if (!x || x.kind === "disable") return;
  try {
    if (x.kind === "preview") {
      plan = planFor(x.node);
      const p = await api.schedulePreview(x.node, plan);
      if (n === seq) preview.value = p;
    } else {
      busy.value = true;
      const t = await api.scheduleLog(x.node);
      if (n !== seq) return;
      log.value = t;
      busy.value = false;
      await nextTick();
      const el = document.querySelector(".ds-log");
      if (el) el.scrollTop = el.scrollHeight;
    }
  } catch (e) {
    if (n === seq) {
      err.value = toCommandError(e).message;
      busy.value = false;
    }
  }
});

/** Lines of both crontabs, marked added / removed (longest common subsequence). */
const cronDiff = computed(() => {
  const p = preview.value;
  if (!p) return [];
  const split = (t: string) => (t ? t.replace(/\n$/, "").split("\n") : []);
  const a = split(p.crontab_before);
  const b = split(p.crontab_after);
  const dp = Array.from({ length: a.length + 1 }, () => new Array<number>(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) for (let j = b.length - 1; j >= 0; j--) dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const out: { c: string; t: string }[] = [];
  for (let i = 0, j = 0; i < a.length || j < b.length; ) {
    if (i < a.length && j < b.length && a[i] === b[j]) out.push({ c: "", t: `  ${a[i++]}` }), j++;
    else if (i < a.length && (j >= b.length || dp[i + 1][j] >= dp[i][j + 1])) out.push({ c: "del", t: `- ${a[i++]}` });
    else out.push({ c: "add", t: `+ ${b[j++]}` });
  }
  return out;
});
const BAD = /失败|没有完成|错误|denied|error/i;
const lines = computed(() => {
  const q = query.value.trim().toLowerCase();
  return log.value
    .split("\n")
    .filter((l) => l && (!onlyFail.value || BAD.test(l)) && (!q || l.toLowerCase().includes(q)))
    .map((t) => ({ t, bad: BAD.test(t) }));
});

async function act() {
  const x = d.value;
  if (!x || busy.value) return;
  busy.value = true;
  err.value = "";
  try {
    if (x.kind === "preview" && plan) await sched.save(x.node, plan);
    else await sched.remove(x.node);
    if (sched.dlg === x) close();
  } catch (e) {
    if (sched.dlg === x) err.value = toCommandError(e).message;
  } finally {
    busy.value = false;
  }
}
const TABS = [
  { value: "cron" as const, label: "crontab 改动" },
  { value: "script" as const, label: "脚本" },
  { value: "conf" as const, label: "设置" },
];
const update = computed(() => !!status.value?.installed);
</script>

<template>
  <Dialog :open="kind === 'preview'" :title="update ? '更新服务器定时备份前确认' : '安装服务器定时备份前确认'" :width="600" :icon="FileCode" @close="close">
    <p class="dlg-desc">将写入备份目录下的脚本和设置文件，并更新当前 SSH 账号 {{ sv.node?.user }} 的定时任务（crontab）。只增改带 OPENSVN-BACKUP 标记的行，不需要管理员权限。</p>
    <ErrNote v-if="err" :title="preview ? '没有写入' : '读不到预览'" :text="err" />
    <div v-if="preview" class="ds-form">
      <div class="ds-group">
        <Seg v-model="tab" :options="TABS" />
        <span v-if="tab !== 'cron'" class="ds-path">{{ tab === "script" ? preview.script_path : preview.conf_path }}</span>
      </div>
      <pre v-if="tab === 'cron'" class="ds-code"><span v-for="(l, i) in cronDiff" :key="i" :class="l.c">{{ l.t }}</span></pre>
      <pre v-else class="ds-code">{{ tab === "script" ? preview.script : preview.conf }}</pre>
    </div>
    <p v-else-if="!err" class="dlg-desc">正在读取服务器…</p>
    <template #footer>
      <Btn variant="out" @click="close">取消</Btn>
      <Btn variant="primary" :loading="busy" :disabled="!preview" @click="act">{{ update ? "确认更新到服务器" : "确认安装到服务器" }}</Btn>
    </template>
  </Dialog>

  <Dialog :open="kind === 'log'" title="服务器定时备份日志" :width="600" :icon="FileText" @close="close">
    <p class="dlg-desc">时间为服务器时区{{ status ? `（${status.timezone.offset}）` : "" }}，只显示日志末尾部分。</p>
    <ErrNote v-if="err" title="读不到日志" :text="err" />
    <div v-else class="ds-form">
      <div class="ds-row">
        <label class="ds-check"><input v-model="onlyFail" type="checkbox" />只看失败记录</label>
        <input v-model="query" class="input" type="search" placeholder="搜索仓库名或关键词" aria-label="搜索日志" />
        <CopyBtn :text="() => lines.map((l) => l.t).join('\n')" label="复制日志" title="复制日志" />
      </div>
      <pre v-if="lines.length" class="ds-code ds-log"><span v-for="(l, i) in lines" :key="i" :class="{ bad: l.bad }">{{ l.t }}</span></pre>
      <p v-else class="dlg-desc">{{ busy ? "正在读取…" : log ? "没有匹配的记录" : "还没有日志" }}</p>
    </div>
    <template #footer><Btn variant="primary" @click="close">关闭</Btn></template>
  </Dialog>

  <Dialog :open="kind === 'disable'" title="停用服务器定时备份？" :width="484" :icon="TriangleAlert" danger @close="close">
    <p class="dlg-desc">停用后，服务器不再按计划自动备份「{{ sv.node?.name }}」上的仓库。</p>
    <div class="note ds-note ok"><span><b>已有备份会完整保留</b>停用只从 {{ sv.node?.user }} 的定时任务表（crontab）中移除 OpenSvn 添加的计划，并删除它的脚本和设置文件；不会删除任何备份，也不影响其他定时任务。</span></div>
    <ErrNote v-if="err" title="没能停用" :text="err" />
    <template #footer>
      <Btn variant="out" @click="close">取消</Btn>
      <Btn variant="red" :loading="busy" @click="act">确认停用</Btn>
    </template>
  </Dialog>
</template>
