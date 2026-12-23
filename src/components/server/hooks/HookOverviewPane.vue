<script setup lang="ts">
import { Ban, FileCode, ListChecks, Play, RefreshCw, ShieldCheck, Users } from "lucide-vue-next";
import { computed } from "vue";
import type { HookForm, HookName, PostCommitCfg, PreCommitCfg, PreLockCfg, PreUnlockCfg, RevpropCfg, StartCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import { hookTitle, isPost, names, offHours, periodsText, serverClock } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import ErrorState from "../../ui/ErrorState.vue";
import Banner from "./Banner.vue";
import HookTag from "./HookTag.vue";
import PaneHead from "./PaneHead.vue";
import SampleBar from "./SampleBar.vue";
import { newRule } from "./rules";
import { listText, t } from "../../../i18n";

/** Who is stopped, when, on which folders; nothing here repeats the list on the left. */
const h = useHooksStore();
const sv = useServerStore();
const hooks = computed(() => h.forms?.hooks ?? []);
const of = (name: HookName) => h.formOf(name);
const count = (state: HookForm["state"]) => hooks.value.filter((f) => f.state === state).length;
const empty = computed(() => !!h.forms && hooks.value.every((f) => f.state === "none"));
const newRepo = computed(() => !!h.forms && !h.forms.users.length && !h.forms.accounts_error);
const zone = computed(() => serverClock(h.forms?.server_time ?? "").zone);
const tags = computed(() =>
  (
    [
      ["ok", t("拦截中 {n}", { n: hooks.value.filter((f) => f.state === "active" && !isPost(f.hook)).length }), hooks.value.some((f) => f.state === "active" && !isPost(f.hook))],
      ["hollow", t("已开无规则 {n}", { n: count("no_rule") }), count("no_rule")],
      ["warn", t("手工脚本 {n}", { n: count("manual") }), count("manual")],
      ["neu", t("自己的脚本 {n}", { n: count("custom") }), count("custom")],
      ["err", t("示例脚本 {n}", { n: count("sample") }), count("sample")],
      ["err", t("脚本出错 {n}", { n: count("error") }), count("error")],
    ] as [string, string, number | boolean][]
  ).filter((x) => x[2]),
);
const broken = computed(() => hooks.value.filter((f) => f.state === "error"));
const op = (hook: string) => (hook === "pre-revprop-change" ? t("修改历史提交说明") : hook === "pre-lock" ? t("锁定") : hook === "pre-unlock" ? t("解锁") : t("提交"));

interface Row {
  key: string;
  title: string;
  scope: string;
  who: string[];
  when: string;
  hook: HookName;
  action: string;
  err?: string;
  run: () => void;
}
const open = (hook: HookName, rule = "") => {
  h.select(hook);
  if (!h.ask) h.rule = rule;
};
const except = (list: string[]) => t("例外：{who}", { who: list.length ? listText(list) : t("无") });
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const row = (r: Omit<Row, "key" | "run" | "action"> & Partial<Pick<Row, "key" | "run" | "action">>) =>
    out.push({ key: r.key ?? r.hook, action: t("修改", { ctx: "edit" }), run: () => open(r.hook), ...r });
  /** A hook whose script is not OpenSvn's rules: what it stops cannot be listed. */
  const other = (f: HookForm | undefined) => {
    if (!f || isPost(f.hook)) return false;
    const base = { hook: f.hook, title: hookTitle(f.hook), scope: t("要看脚本内容"), when: t("要看脚本内容") };
    if (f.state === "sample") row({ ...base, err: t("示例脚本"), scope: t("整个仓库（原样 SVN 示例）"), who: [t("示例无法运行，现在所有{op}都会被拒绝", { op: op(f.hook) })], when: t("持续拒绝，需替换或停用"), action: t("查看") });
    else if (f.state === "error") row({ ...base, err: t("脚本出错"), who: [f.error?.line ? t("第 {line} 行有错误，现在所有人都被拦下", { line: f.error.line }) : t("脚本无法运行，现在所有人都被拦下")], when: t("需要立即修复"), action: t("查看脚本"), run: () => h.fix(f.hook) });
    else if (f.state === "manual") row({ ...base, who: [t("脚本被手工改过，读不出规则")], action: t("查看") });
    else if (f.state === "custom") row({ ...base, who: [t("自己的脚本，读不出规则")], action: t("查看") });
    else return false;
    return true;
  };

  const start = of("start-commit");
  if (!other(start) && start?.state === "active") {
    const c = start.config as StartCommitCfg;
    row({ hook: "start-commit", title: hookTitle("start-commit"), scope: t("整个仓库（上传文件前）"), who: [t("仅允许 {who}", { who: names(c.allowed) }), except(c.exceptions)], when: periodsText(c.periods) });
  }
  const pre = of("pre-commit");
  if (!other(pre) && pre?.state === "active") {
    const c = pre.config as PreCommitCfg;
    for (const r of c.dirs.filter((x) => x.enabled))
      row({ key: r.id, hook: "pre-commit", title: r.name, scope: r.path + (r.recursive ? t("（含子目录）") : ""), who: [t("仅允许 {who}", { who: names(r.allowed) }), except(r.exceptions)], when: periodsText(r.periods), run: () => open("pre-commit", r.id) });
    if (c.guard) row({ key: "merge", hook: "pre-commit", title: t("只允许管理员合并"), scope: listText(c.guard.protected), who: [t("仅允许 {who} 合并", { who: names(c.guard.admins) })], when: t("任何时间") });
  }
  const rev = of("pre-revprop-change");
  if (!other(rev) && rev?.state === "active") {
    const c = rev.config as RevpropCfg;
    const who = c.mode === "own" ? t("只有本人可以修改") : c.mode === "listed" ? t("仅 {who} 可修改", { who: names(c.allowed) }) : t("仅本人或 {who} 可修改", { who: names(c.allowed) });
    row({ hook: "pre-revprop-change", title: t("修改历史提交说明限制"), scope: t("全部历史版本说明"), who: [who], when: t("任何时间") });
  }
  const lock = of("pre-lock");
  if (!other(lock) && lock?.state === "active") {
    const c = lock.config as PreLockCfg;
    const scope = [c.paths.length ? listText(c.paths) : "", c.extensions.length ? listText(c.extensions.map((e) => `.${e}`)) : ""].filter(Boolean).join(t(" 中的 ")) || t("所有文件");
    row({ hook: "pre-lock", title: t("文件锁定范围与防抢锁"), scope, who: [t("仅允许 {who} 锁定", { who: c.allowed.length ? listText(c.allowed) : t("所有人") }), c.forbid_steal ? t("禁止强行抢锁") : t("可以强行抢锁")], when: t("任何时间") });
  }
  const unlock = of("pre-unlock");
  if (!other(unlock) && unlock?.state === "active") {
    const c = unlock.config as PreUnlockCfg;
    row({ hook: "pre-unlock", title: t("解开别人的锁"), scope: t("所有文件"), who: [t("仅允许 {who}", { who: names(c.allowed) }), t("持锁人始终可以解开自己的锁")], when: t("任何时间") });
  }
  return out;
});

/** The checks that apply everywhere, and the hooks that are on but stop nothing. */
const cells = computed(() => {
  const out: { key: string; hook: HookName; title: string; desc: string; tone: string; tag: string }[] = [];
  const pre = of("pre-commit");
  if (pre?.state === "active") {
    const r = (pre.config as PreCommitCfg).rules;
    const text = [r.require_message.enabled ? t("至少 {n} 字", { n: r.require_message.min_chars }) : "", r.ticket.enabled ? t("带 {format} 单号", { format: r.ticket.format }) : ""].filter(Boolean);
    if (text.length) out.push({ key: "msg", hook: "pre-commit", title: t("提交说明与单号"), desc: listText(text), tone: "ok", tag: t("拦截中") });
    const size = [
      r.max_file_size.enabled ? t("单文件上限 {n} MB", { n: Math.round((r.max_file_size.max_bytes / 1048576) * 100) / 100 }) : "",
      r.forbidden_extensions.enabled ? t("禁止 {list}", { list: listText(r.forbidden_extensions.extensions.map((e) => `.${e}`)) }) : "",
    ].filter(Boolean);
    if (size.length) out.push({ key: "size", hook: "pre-commit", title: t("文件大小与类型"), desc: listText(size), tone: "ok", tag: t("拦截中") });
  }
  if (pre?.state === "disabled" && (pre.config as PreCommitCfg | null)?.guard)
    out.push({ key: "merge-off", hook: "pre-commit", title: t("只允许管理员合并"), desc: t("已装好，pre-commit 停用中，现在合并不会被拦"), tone: "neu", tag: t("已停用") });
  for (const f of hooks.value) {
    const name = t("{title}（{hook}）", { title: hookTitle(f.hook), hook: f.hook });
    if (f.state === "no_rule") out.push({ key: f.hook, hook: f.hook, title: name, desc: isPost(f.hook) ? t("已开启但什么都不记录、不通知") : t("已开启但没有任何规则，现在直接放行"), tone: "hollow", tag: t("已开无规则") });
    else if (f.state === "disabled") out.push({ key: f.hook, hook: f.hook, title: name, desc: f.hook === "pre-revprop-change" ? t("已停用，SVN 不允许修改历史提交说明") : isPost(f.hook) ? t("已停用，不会记录或通知") : t("已停用，当前不会拦截"), tone: "neu", tag: t("已停用") });
  }
  const post = of("post-commit");
  if (post?.state === "active") {
    const c = post.config as PostCommitCfg;
    const parts = [c.message_enabled ? t("返回提交成功提示") : "", c.notify.enabled ? t("发送到群机器人") : ""].filter(Boolean);
    out.push({ key: "post-commit", hook: "post-commit", title: t("提交完成后"), desc: listText(parts), tone: "info", tag: t("通知中") });
  }
  return out;
});
const locals = computed(() => hooks.value.filter((f) => f.local_script && !["custom", "manual"].includes(f.state)));

const STARTERS = computed(() => [
  {
    key: "dir",
    title: t("限制非工作时间提交到发布分支"),
    desc: t("指定哪些人可以在夜间和周末提交，其他人会被拦下并看到原因。"),
    hook: "pre-commit" as HookName,
    run: () =>
      h.start("pre-commit", (d: PreCommitCfg) => {
        const rule = newRule({ name: t("发布分支非工作时间保护"), path: "/branches/release", periods: offHours() });
        d.dirs.push(rule);
        h.rule = rule.id;
      }),
  },
  {
    key: "spec",
    title: t("要求写提交说明、带单号并限制大小"),
    desc: t("不依赖仓库账号，新仓库也能直接开启，避免空白提交和大文件入库。"),
    hook: "pre-commit" as HookName,
    run: () =>
      h.start("pre-commit", (d: PreCommitCfg) => {
        d.rules.require_message.enabled = d.rules.ticket.enabled = d.rules.max_file_size.enabled = true;
      }),
  },
  {
    key: "lock",
    title: t("限制锁定范围并禁止抢别人的锁"),
    desc: t("只让指定的人锁定资源目录，防止设计稿或二进制文件冲突。"),
    hook: "pre-lock" as HookName,
    run: () =>
      h.start("pre-lock", (d: PreLockCfg) => {
        d.forbid_steal = true;
      }),
  },
]);
</script>

<template>
  <div class="paper hk-pane">
    <PaneHead :title="t('总览')">
      <span v-if="empty" class="hk-tag is-neu">{{ t("9 个钩子均未启用") }}</span>
      <span v-for="x in tags" v-else :key="x[1]" :class="['hk-tag', `is-${x[0]}`]">{{ x[1] }}</span>
      <template #acts><Btn variant="out" size="sm" :disabled="!h.forms" @click="h.sim = true"><Play class="ic sm" />{{ t("试一下") }}</Btn></template>
    </PaneHead>
    <ErrorState v-if="!h.forms && h.formsError" :title="t('没能读取钩子设置')" :detail="h.formsError">
      <Btn variant="primary" size="sm" @click="h.refresh()"><RefreshCw class="ic sm inv" />{{ t("重试读取") }}</Btn>
    </ErrorState>
    <div v-else-if="h.forms" class="hk-body">
      <SampleBar />
      <Banner v-if="h.formsError" tone="warn" :title="t('没能读取钩子设置')">{{ h.formsError }}</Banner>
      <Banner v-if="h.forms.accounts_error" tone="warn" :title="t('读不到账号和权限文件')">{{ h.forms.accounts_error }}</Banner>
      <Banner v-for="f in broken" :key="f.hook" tone="err" :title="f.error?.line ? t('{title}（{hook}）脚本第 {line} 行有错误', { title: hookTitle(f.hook), hook: f.hook, line: f.error.line }) : t('{title}（{hook}）脚本无法运行', { title: hookTitle(f.hook), hook: f.hook })">
        {{ isPost(f.hook) ? t("操作能成功，但钩子会报错。请查看并修复脚本。") : t("当前会拒绝所有{op}。请查看并修复脚本。", { op: op(f.hook) }) }}
        <template #acts>
          <Btn variant="primary" size="sm" @click="h.fix(f.hook)"><FileCode class="ic sm inv" />{{ t("查看脚本") }}</Btn>
          <Btn variant="out" size="sm" :disabled="!!h.busy" @click="h.toggle(f.hook)"><Ban class="ic sm" />{{ t("先停用") }}</Btn>
        </template>
      </Banner>

      <template v-if="empty">
        <Banner v-if="newRepo" tone="info" :title="t('这是一个新仓库，还没有创建仓库账号')">
          {{ t("按人员与组限制提交需要先有账号；提交说明、单号、文件大小和类型检查不依赖账号，现在就可以开启。") }}
          <template #acts><Btn variant="primary" size="sm" @click="sv.tab = 'acl'"><Users class="ic sm inv" />{{ t("去创建账号") }}</Btn></template>
        </Banner>
        <div class="hk-hero">
          <h4>{{ newRepo ? t("从第一条保护规则开始") : t("这个仓库还没有创建任何钩子") }}</h4>
          <p>{{ t("现在提交和锁定都会直接放行；修改历史提交说明本来就不允许（没有 pre-revprop-change 钩子时 SVN 一律拒绝）。可以从下面的常见场景直接进入设置草稿，设好后点「应用改动」才会生效。") }}</p>
          <div class="hk-starters">
            <button v-for="s in STARTERS" :key="s.key" type="button" :data-starter="s.key" @click="s.run()">
              <b>{{ s.title }}</b><span>{{ s.desc }}</span><small>{{ hookTitle(s.hook) }} {{ s.hook }}</small>
            </button>
          </div>
        </div>
      </template>

      <template v-else>
        <section class="hk-blk" data-block="rules">
          <div class="hk-blk-h">
            <span class="hk-blk-t"><ShieldCheck class="ic sm" />{{ t("现在谁、什么时间、对哪些目录会被拦下") }}</span>
            <span class="hk-muted">{{ t("时间以服务器时间（{zone}）为准", { zone }) }}</span>
          </div>
          <table v-if="rows.length" class="hk-ov">
            <thead>
              <tr>
                <th>{{ t("规则与作用目录") }}</th>
                <th class="c-who">{{ t("允许谁与例外") }}</th>
                <th class="c-when">{{ t("限制时段") }}</th>
                <th class="c-hook">{{ t("触发时机") }}</th>
                <th class="c-act">{{ t("操作") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="r in rows" :key="r.key" :class="{ 'is-err': r.err }" @click="r.run()">
                <td>
                  <div class="hk-ov-t">{{ r.title }}<span v-if="r.err" class="hk-tag is-err">{{ r.err }}</span></div>
                  <div class="hk-ov-p" :title="r.scope">{{ r.scope }}</div>
                  <div class="hk-ov-inline">{{ t("触发时机：{when}", { when: hookTitle(r.hook) }) }}</div>
                </td>
                <td><div v-for="(w, i) in r.who" :key="i" :class="{ 'hk-muted': i > 0 }">{{ w }}</div></td>
                <td>{{ r.when }}</td>
                <td class="c-hook"><span class="hk-muted">{{ hookTitle(r.hook) }}</span></td>
                <td class="c-act"><Btn variant="out" size="xs" @click.stop="r.run()">{{ r.action }}</Btn></td>
              </tr>
            </tbody>
          </table>
          <p v-else class="hk-blank">{{ t("现在没有按人员、时间或目录拦截的规则。") }}</p>
        </section>

        <section v-if="cells.length" class="hk-blk" data-block="specs">
          <div class="hk-blk-h">
            <span class="hk-blk-t"><ListChecks class="ic sm" />{{ t("整个仓库通用的规范与放行说明") }}</span>
            <Btn variant="ghost" size="xs" @click="open('pre-commit')">{{ t("调整规范") }}</Btn>
          </div>
          <div class="hk-cells">
            <button v-for="c in cells" :key="c.key" type="button" :data-cell="c.key" @click="open(c.hook)">
              <span><b>{{ c.title }}</b><span>{{ c.desc }}</span></span>
              <HookTag :tone="c.tone" :text="c.tag" />
            </button>
          </div>
        </section>

        <Banner v-for="f in locals" :key="f.hook" :icon="FileCode" :title="t('保留了原有脚本 {file}', { file: f.local_script ?? '' })">
          {{ isPost(f.hook) ? t("服务器会接着运行它。") : t("上面的规则通过后，服务器会接着运行它。「试一下」不会真的运行它，结果无法预先判断。") }}
          <template #acts><Btn variant="out" size="sm" @click="h.select(f.local_script ?? '', true)">{{ t("查看脚本") }}</Btn></template>
        </Banner>
      </template>
    </div>
  </div>
</template>
