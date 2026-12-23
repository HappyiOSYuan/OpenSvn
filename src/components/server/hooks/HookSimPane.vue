<script setup lang="ts">
import { ArrowLeft, Ban, CircleCheck, CircleDashed, Eye, Play, ShieldAlert, ShieldCheck, TriangleAlert } from "lucide-vue-next";
import { computed, onMounted, ref, watch } from "vue";
import * as api from "../../../api/server";
import type { HookName, HookTryOp, HookTryResult, HookTryStep, PreCommitCfg, PreLockCfg, PreUnlockCfg, RevpropCfg, StartCommitCfg, HookPeriod } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import { DAYS, covers, dayName, hookTitle, inPeriods, isHook, isOvernight, serverClock, tidyTime, under, validStart } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import ErrLine from "../ErrLine.vue";
import Banner from "./Banner.vue";
import PaneHead from "./PaneHead.vue";
import { t } from "../../../i18n";

/** Judge one made up operation by the applied rules; nothing in the repository changes. */
const h = useHooksStore();
const sv = useServerStore();
const now = computed(() => serverClock(h.forms?.server_time ?? ""));
const users = computed(() => h.forms?.users ?? []);
const op = ref<HookTryOp>("commit");
const user = ref(users.value.find((u) => u.enabled)?.name ?? "");
const day = ref(now.value.day);
const time = ref(now.value.time);
const paths = ref("/trunk/README.md");
const steal = ref(false);
const rev = ref(sv.repos.find((r) => r.name === sv.curRepo)?.youngest ?? 1);
const result = ref<HookTryResult | null>(null);
const busy = ref(false);
const error = ref("");
let seq = 0;

const form = computed(() => ({ op: op.value, user: user.value.trim(), day: day.value, time: time.value, paths: paths.value.split("\n").map((p) => p.trim()).filter(Boolean), steal: steal.value, rev: rev.value }));
const problem = computed(() => {
  if (!form.value.user) return t("填一个账号名");
  if (!validStart(time.value)) return t("时间要写成 00:00 到 23:59");
  if (op.value !== "revprop" && !form.value.paths.length) return t("填要操作的目录或文件");
  return "";
});
async function run() {
  if (problem.value) return;
  const my = ++seq;
  const where = `${sv.nodeId}\n${sv.curRepo}`;
  busy.value = true;
  error.value = "";
  const input = form.value;
  try {
    const r = await api.hookTry(sv.nodeId, sv.curRepo ?? "", {
      ...input,
      steal: input.op === "lock" || input.op === "unlock" ? input.steal : undefined,
      rev: input.op === "revprop" ? input.rev : undefined,
    });
    if (my === seq && where === `${sv.nodeId}\n${sv.curRepo}`) result.value = r;
  } catch (e) {
    if (my === seq && where === `${sv.nodeId}\n${sv.curRepo}`) (error.value = sv.noteErr(e)), (result.value = null);
  } finally {
    if (my === seq) busy.value = false;
  }
}
// An answer belongs to the values it was asked with.
watch(
  () => JSON.stringify(form.value),
  () => ((result.value = null), (error.value = ""), seq++, (busy.value = false)),
);
watch(
  () => sv.curRepo,
  () => ((result.value = null), seq++),
);
onMounted(() => void (problem.value || run()));

// ---- quick scenarios, made from the applied rules and the real accounts ----
interface Scene {
  key: string;
  label: string;
  op: HookTryOp;
  user: string;
  day: number;
  time: string;
  path: string;
  steal?: boolean;
}
function moment(periods: HookPeriod[]): [number, string] {
  const p = periods.find((x) => x.days.length && validStart(x.start));
  if (!p) return [now.value.day, now.value.time];
  const s = Number(p.start.slice(0, 2)) * 60 + Number(p.start.slice(3));
  const e = p.end === "24:00" || isOvernight(p) ? 1440 : Number(p.end.slice(0, 2)) * 60 + Number(p.end.slice(3));
  const m = Math.min(e - 1, s + 30);
  return [p.days[0], `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`];
}
const scenes = computed<Scene[]>(() => {
  const f = h.forms;
  if (!f) return [];
  const active = <T,>(name: HookName) => {
    const x = h.formOf(name);
    return x?.state === "active" ? (x.config as T) : null;
  };
  const people = f.users.filter((u) => u.enabled).map((u) => u.name);
  const inside = (list: string[]) => people.find((u) => covers(list, u, f));
  const outside = (list: string[]) => people.find((u) => !covers(list, u, f));
  const out: Scene[] = [];
  // Without an account that fits its name, a case is not offered.
  const add = (key: string, label: string, o: HookTryOp, who: string | undefined, at: [number, string], path: string, steal?: boolean) =>
    who && out.push({ key, label, op: o, user: who, day: at[0], time: at[1], path, steal });
  const here: [number, string] = [now.value.day, now.value.time];

  const dirs = active<PreCommitCfg>("pre-commit")?.dirs.filter((r) => r.enabled) ?? [];
  const dir = dirs[0];
  const start = active<StartCommitCfg>("start-commit");
  const rule = dir ?? start;
  if (rule) {
    const path = dir ? `${dir.path === "/" ? "" : dir.path}/example.txt` : "/trunk/README.md";
    const at = moment(rule.periods);
    add("block", t("名单外的人提交"), "commit", outside([...rule.allowed, ...rule.exceptions]), at, path);
    // Someone on the list who also gets through every other rule that looks at this commit.
    const applying = [...(start ? [start] : []), ...dirs.filter((r) => under(path, r.path, r.recursive))].filter((r) => inPeriods(r.periods, at[0], at[1]));
    const through = people.find((u) => covers(rule.allowed, u, f) && applying.every((r) => covers([...r.allowed, ...r.exceptions], u, f)));
    add("pass", t("名单内的人提交"), "commit", through, at, path);
  }
  if (active<RevpropCfg>("pre-revprop-change")) add("revprop", t("修改历史说明"), "revprop", people[0], here, "/trunk");
  const lock = active<PreLockCfg>("pre-lock");
  if (lock) {
    const fits = (p: string) => (!lock.paths.length || lock.paths.some((d) => under(p, d))) && (!lock.extensions.length || lock.extensions.some((e) => p.toLowerCase().endsWith(`.${e}`)));
    const folder = lock.paths[0] ?? "/trunk";
    const within = `${folder === "/" ? "" : folder}/example.${lock.extensions[0] ?? "bin"}`;
    const listed = lock.allowed.length ? inside(lock.allowed) : people[0];
    if (lock.allowed.length) add("lock", t("名单外的人锁文件"), "lock", outside(lock.allowed), here, within);
    const beyond = ["/example.txt", "/example.bin", "/outside/example.txt", "/outside/example.bin", "/outside/example.tmp"].find((p) => !fits(p));
    if (beyond) add("outside", t("锁定范围外的文件"), "lock", listed ?? people[0], here, beyond);
    if (lock.forbid_steal)
      add("steal", t("抢别人的锁"), "lock", people.find((u) => (!lock.allowed.length || covers(lock.allowed, u, f)) && !covers(lock.steal_exceptions, u, f)), here, within, true);
  }
  if (active<PreUnlockCfg>("pre-unlock")) add("unlock", t("解别人的锁"), "unlock", people[0], here, "/trunk/README.md", true);
  const broken = f.hooks.find((x) => x.state === "error" && !x.hook.startsWith("post-"));
  if (broken) {
    const o: HookTryOp = broken.hook === "pre-revprop-change" ? "revprop" : broken.hook === "pre-lock" ? "lock" : broken.hook === "pre-unlock" ? "unlock" : "commit";
    add("error", t("脚本出错"), o, people[0], here, "/trunk/README.md");
  }
  return out;
});
const scene = ref("");
function use(s: Scene) {
  op.value = s.op;
  user.value = s.user;
  day.value = s.day;
  time.value = s.time;
  paths.value = s.path;
  steal.value = !!s.steal;
  scene.value = s.key;
  // The watcher that clears the old answer runs first.
  void Promise.resolve().then(run);
}

const VERDICT = computed(() => ({
  pass: { tone: "pass", icon: ShieldCheck, title: t("会被放行") },
  refuse: { tone: "block", icon: ShieldAlert, title: t("会被拦下") },
  error: { tone: "block", icon: ShieldAlert, title: t("脚本出错，操作会被拒绝") },
  unknown: { tone: "unknown", icon: TriangleAlert, title: t("无法预先判断") },
}));
const verdictText = computed(() => {
  const r = result.value;
  if (!r) return "";
  if (r.verdict === "unknown") return t("有些检查要实际提交或运行脚本才知道，这里不会运行。实际操作仍可能被拦下。");
  const hit = r.steps.find((s) => s.result === "refuse" || s.result === "error");
  if (hit?.note) return hit.note;
  if (r.verdict === "error") return t("{script} 运行出错，实际操作会被拒绝。", { script: hit?.script ?? "" });
  if (r.verdict === "pass") return t("按已应用的规则，这次操作会通过。");
  if (!hit) return "";
  return hit.rule ? t("命中规则「{rule}」", { rule: hit.rule }) : t("{title}（{hook}）拒绝了这次操作。", { title: hookTitle(hit.hook), hook: hit.hook });
});
const STEP = computed<Record<HookTryStep["result"], { tag: string; tone: string; icon: unknown }>>(() => ({
  pass: { tag: t("通过"), tone: "ok", icon: CircleCheck },
  refuse: { tag: t("在此拦下"), tone: "err", icon: Ban },
  error: { tag: t("脚本出错"), tone: "err", icon: Ban },
  unknown: { tag: t("无法预先判断"), tone: "warn", icon: TriangleAlert },
  skipped: { tag: t("未执行"), tone: "neu", icon: CircleDashed },
  none: { tag: t("没有这个钩子"), tone: "neu", icon: CircleDashed },
}));
const stepName = (s: HookTryStep) => (s.script.endsWith(".local") ? t("原有脚本") : hookTitle(s.hook));
const errorStep = computed(() => (result.value?.verdict === "error" ? result.value.steps.find((s) => s.result === "error") : undefined));
const localStep = computed(() => (result.value?.verdict === "unknown" ? result.value.steps.find((s) => s.result === "unknown") : undefined));
function view(s: HookTryStep) {
  if (isHook(s.hook) && h.formOf(s.hook)?.error) h.fix(s.hook);
  else h.select(h.entry(s.script) ? s.script : s.hook, true);
}
</script>

<template>
  <div class="paper hk-pane hk-sim">
    <PaneHead :title="t('试一下')">
      <template #before><Btn variant="ghost" size="xs" @click="h.sim = false"><ArrowLeft class="ic sm" />{{ t("返回") }}</Btn></template>
      <span class="hk-tag is-neu">{{ t("只按规则推演，不改动仓库") }}</span>
    </PaneHead>
    <div class="hk-sim-g">
      <form class="hk-sim-form" @submit.prevent="run">
        <template v-if="scenes.length">
          <span class="hk-label">{{ t("快捷场景") }}</span>
          <div class="hk-chips">
            <button v-for="s in scenes" :key="s.key" type="button" :class="['hk-fchip', { on: scene === s.key }]" :aria-pressed="scene === s.key" :data-scene="s.key" @click="use(s)">{{ s.label }}</button>
          </div>
        </template>
        <label class="hk-field"><span class="hk-label">{{ t("模拟操作") }}</span>
          <select v-model="op" class="input" @change="scene = ''">
            <option value="commit">{{ t("提交") }}</option>
            <option value="revprop">{{ t("修改历史提交说明") }}</option>
            <option value="lock">{{ t("锁定文件") }}</option>
            <option value="unlock">{{ t("解锁文件") }}</option>
          </select>
        </label>
        <label class="hk-field"><span class="hk-label">{{ t("操作账号") }}</span>
          <select v-if="users.length" v-model="user" class="input" @change="scene = ''">
            <option v-for="u in users" :key="u.name" :value="u.name">{{ u.enabled ? u.name : t("{name}（已停用）", { name: u.name }) }}</option>
          </select>
          <input v-else v-model="user" class="input mono" type="text" spellcheck="false" :placeholder="t('手填用户名')" />
        </label>
        <div class="hk-field"><span class="hk-label">{{ t("服务器时间（{zone}）", { zone: now.zone }) }}</span>
          <span class="hk-row">
            <select v-model.number="day" class="input hk-day-sel" :aria-label="t('星期')"><option v-for="d in DAYS" :key="d" :value="d">{{ dayName(d) }}</option></select>
            <input class="input mono hk-grow" type="text" maxlength="5" :value="time" :aria-label="t('时间')" @change="time = tidyTime(($event.target as HTMLInputElement).value)" />
          </span>
        </div>
        <label v-if="op === 'revprop'" class="hk-field"><span class="hk-label">{{ t("版本号") }}</span><input v-model.number="rev" class="input mono" type="number" min="0" /></label>
        <label v-else class="hk-field"><span class="hk-label">{{ t("目标目录或文件") }}<small>{{ t("每行一个") }}</small></span><textarea v-model="paths" class="ta2 mono hk-paths" rows="2" spellcheck="false" /></label>
        <label v-if="op === 'lock' || op === 'unlock'" class="hk-check"><input v-model="steal" type="checkbox" />{{ op === "lock" ? t("文件已被别人锁定，强行抢锁") : t("解开的是别人的锁") }}</label>
        <span v-if="problem" class="hk-field-err">{{ problem }}</span>
        <Btn variant="primary" size="sm" type="submit" :loading="busy" :disabled="!!problem"><Play class="ic sm inv" />{{ result ? t("重新判断") : t("判断") }}</Btn>
      </form>

      <div class="hk-sim-res" role="status">
        <Banner v-if="h.dirtyHook" tone="warn">{{ t("按已应用的规则判断，未应用的改动不算在内。") }}</Banner>
        <ErrLine v-if="error" :text="error" />
        <p v-if="!result && !error" class="hk-blank">{{ busy ? t("正在判断") : t("选好操作、账号和时间，再点「判断」。") }}</p>
        <template v-if="result">
          <div :class="['hk-verdict', `is-${VERDICT[result.verdict].tone}`]" :data-verdict="result.verdict">
            <span class="hk-verdict-ic"><component :is="VERDICT[result.verdict].icon" /></span>
            <div>
              <h4>{{ VERDICT[result.verdict].title }}</h4>
              <p>{{ verdictText }}</p>
              <div v-if="errorStep" class="hk-row hk-verdict-a">
                <Btn variant="primary" size="sm" @click="view(errorStep)">{{ t("查看脚本") }}</Btn>
                <Btn v-if="isHook(errorStep.hook)" variant="out" size="sm" :disabled="!!h.busy" @click="h.toggle(errorStep.hook)">{{ t("先停用") }}</Btn>
              </div>
              <div v-if="localStep" class="hk-row hk-verdict-a"><Btn variant="out" size="sm" @click="view(localStep)">{{ t("查看脚本") }}</Btn></div>
            </div>
          </div>
          <p v-if="op === 'commit'" class="hk-fine">{{ t("提交说明、单号、文件大小要看实际提交，这里不判断。") }}</p>
          <div v-if="result.output" class="hk-reject">
            <div><Eye aria-hidden="true" />{{ t("对方客户端会看到") }}</div>
            <pre data-preview="try">{{ result.output }}</pre>
          </div>
          <section class="hk-blk">
            <div class="hk-blk-h"><span class="hk-blk-t">{{ t("逐关判断轨迹") }}</span><span class="hk-muted">{{ t("按服务器实际执行顺序") }}</span></div>
            <div v-for="(s, i) in result.steps" :key="i" :class="['hk-trace', `is-${s.result}`]" :data-step="s.script">
              <component :is="STEP[s.result].icon" class="ic sm" aria-hidden="true" />
              <div>
                <div><b>{{ stepName(s) }} <code>{{ s.script }}</code></b><span :class="['hk-tag', `is-${STEP[s.result].tone}`]">{{ STEP[s.result].tag }}</span></div>
                <div v-if="s.note || s.rule" class="hk-muted">{{ s.note ?? t("命中规则「{rule}」", { rule: s.rule ?? "" }) }}</div>
              </div>
            </div>
          </section>
        </template>
      </div>
    </div>
  </div>
</template>
