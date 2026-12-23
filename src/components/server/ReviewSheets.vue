<script setup lang="ts">
import { T } from "../../i18n/T";
import ErrLine from "./ErrLine.vue";
import { ArrowRight, Check, CircleAlert, CircleCheck, CircleDot, Folder, History, ListChecks, LoaderCircle, ShieldCheck, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { repoAdminTree } from "../../api/server";
import { toCommandError } from "../../api/svn";
import type { AdminTreeEntry } from "../../api/types";
import { useServerStore } from "../../stores/server";
import { relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import AclCell from "./AclCell.vue";
import { listText, t } from "../../i18n";

const sv = useServerStore();
const kind = computed(() => sv.dlg?.kind);
const close = () => {
  if (sv.saving === null && sv.hookStep === null) sv.dlg = null;
};
const rollback = computed(() => (sv.dlg?.kind === "review" ? sv.dlg.rollback : undefined));
const pv = computed(() => sv.preview);

// ---- 保存审阅层 ----
/** One rule that differs; `repo` null: `[/path]`, which every repository reads. */
interface Change { p: string; c: string; repo: string | null; o: ReturnType<typeof sv.cellOf>; n: ReturnType<typeof sv.cellOf> }
const changes = computed<Change[]>(() => {
  const np = pv.value?.parsed ?? null;
  const op = sv.snapshot?.parsed ?? null;
  if (!np) return [];
  const rules = (parsed: typeof op) => {
    const m = new Map<string, string>();
    for (const s of parsed?.sections ?? []) for (const r of s.rules) m.set(`${s.repo ?? ""}\u0000${s.path}\u0000${r.principal}`, r.access);
    return m;
  };
  const before = rules(op);
  const after = rules(np);
  const out: Change[] = [];
  for (const k of new Set([...before.keys(), ...after.keys()])) {
    if (before.get(k) === after.get(k)) continue;
    const [r, p, c] = k.split("\u0000");
    const repo = r || null;
    out.push({ p, c, repo, o: sv.cellOf(p, c, op, repo), n: sv.cellOf(p, c, np, repo) });
  }
  return out.sort((a, b) => a.p.localeCompare(b.p) || a.c.localeCompare(b.c) || (a.repo ?? "").localeCompare(b.repo ?? ""));
});
const touchesAll = computed(() => changes.value.some((c) => c.repo === null));
const affected = computed(() => {
  const used = sv.snapshot?.shared_by?.length ? sv.snapshot.shared_by : (sv.users?.authz.used_by ?? []);
  return used.length ? used : sv.repos.map((r) => r.name);
});
/** Repositories whose `/` nobody can write afterwards. */
const lockedNames = computed(() => listText((pv.value?.locked_repos ?? []).map((r) => r || t("以后新建的仓库"))));
const curLocked = computed(() => !!pv.value?.locked_repos.includes(sv.curRepo ?? ""));
const diffRows = computed(() => {
  const rows: { t: "add" | "del" | "hk" | "ctx"; s: string }[] = [];
  for (const l of (pv.value?.diff ?? "").split("\n")) {
    if (l.startsWith("---") || l.startsWith("+++") || l === "") continue;
    if (l.startsWith("@@")) rows.push({ t: "hk", s: l });
    else if (l.startsWith("+")) rows.push({ t: "add", s: l.slice(1) });
    else if (l.startsWith("-")) rows.push({ t: "del", s: l.slice(1) });
    else rows.push({ t: "ctx", s: l.slice(1) });
  }
  return rows;
});
const lock = computed(() => !!pv.value?.locked_out);
const other = computed(() => !!pv.value?.changed_since_read);
const invalid = computed(() => pv.value !== null && !pv.value.valid);
const blocked = computed(() => !pv.value || lock.value || other.value || invalid.value || sv.previewBusy);
const title = computed(() => {
  if (sv.saving !== null) return rollback.value ? t("正在回滚权限") : t("正在保存权限");
  return rollback.value ? t("回滚到{when} 的权限", { when: rollback.value.time ? relativeDateTime(new Date(rollback.value.time * 1000).toISOString()) : t("这份备份") }) : t("保存权限");
});
const STEPS = computed(() => [
  { t: t("备份旧文件"), h: "conf/authz → conf/.opensvn-backup/" },
  { t: t("写入临时文件并校验"), h: "authz.opensvn-tmp" },
  { t: t("整体替换"), h: "mv authz.opensvn-tmp authz" },
  { t: t("重新读取，确认内容一致"), h: "" },
]);
const save = () => {
  if (!blocked.value) void sv.saveAuthz(rollback.value);
};
function onKey(e: KeyboardEvent) {
  if (kind.value === "review" && e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    save();
  }
}
window.addEventListener("keydown", onKey);
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));

// ---- 保护分支 ----
const target = ref("/trunk");
const adminGroup = ref("");
const mode = ref<"sub" | "whole">("sub");
const writable = ref<string[]>([]);
const subDirs = ref<AdminTreeEntry[]>([]);
const treeBusy = ref(false);
const treeError = ref("");
let treeSeq = 0;
/** svnlook tree 读到的目标第一层目录，勾选的每一项会生成一条规则。 */
async function loadSubDirs() {
  const seq = ++treeSeq;
  subDirs.value = [];
  treeError.value = "";
  if (!sv.curRepo || !target.value.startsWith("/")) return;
  treeBusy.value = true;
  try {
    const dirs = await repoAdminTree(sv.nodeId, sv.curRepo, target.value);
    if (seq !== treeSeq) return;
    subDirs.value = dirs;
    writable.value = writable.value.filter((n) => dirs.some((d) => d.name === n));
  } catch (e) {
    if (seq === treeSeq) treeError.value = toCommandError(e).message.split("\n")[0];
  } finally {
    if (seq === treeSeq) treeBusy.value = false;
  }
}
const toggleDir = (name: string) => {
  writable.value = writable.value.includes(name) ? writable.value.filter((n) => n !== name) : [...writable.value, name];
};
const groups = computed(() => sv.users?.groups ?? []);
const restricted = computed(() => groups.value.filter((g) => g.name !== adminGroup.value && sv.cellOf(target.value, `@${g.name}`, sv.workParsed, sv.curRepo).v === "rw").map((g) => g.name));
const writableList = computed(() => writable.value);
async function runProtect() {
  if (!adminGroup.value || !target.value.startsWith("/")) return;
  try {
    await sv.runProtect({ target: target.value, adminGroup: adminGroup.value, writable: mode.value === "whole" ? [] : writableList.value, restrictedGroups: restricted.value });
  } catch {
    sv.protectPreview = null;
  }
}
watch(kind, (k) => {
  if (k === "protect") {
    target.value = "/trunk";
    mode.value = "sub";
    writable.value = [];
    adminGroup.value = groups.value.find((g) => g.name === "admins")?.name ?? groups.value[0]?.name ?? "";
    sv.protectPreview = null;
    void loadSubDirs();
    void runProtect();
  }
  if (k === "hookInstall") sv.hookError = "";
});
let pt = 0;
watch(target, () => {
  if (kind.value === "protect") window.setTimeout(loadSubDirs, 250);
});
watch([target, adminGroup, mode, writable], () => {
  if (kind.value !== "protect") return;
  window.clearTimeout(pt);
  pt = window.setTimeout(runProtect, 350);
});
const addedRules = computed(() => {
  const rows: string[] = [];
  for (const l of (sv.protectPreview?.preview.diff ?? "").split("\n")) if (l.startsWith("+") && !l.startsWith("+++")) rows.push(l.slice(1));
  return rows;
});
const protectDiffBad = computed(() => !!sv.protectPreview && (!sv.protectPreview.preview.valid || sv.protectPreview.preview.locked_out));

// ---- 安装钩子 ----
// 保存出错时，错误和命令在可滚动区域的最下面：滚到能看见
const rvBody = ref<HTMLElement | null>(null);
watch(
  () => sv.previewError,
  async (e) => {
    if (!e) return;
    await nextTick();
    rvBody.value?.querySelector(".errline")?.scrollIntoView({ block: "end", behavior: "smooth" });
  },
);
const hookFiles = computed(() => sv.hookPv?.files ?? []);
const HOOK_STEPS = computed(() => [t("备份 hooks 目录里会改动的文件"), t("写入新文件"), t("改写 pre-commit 并设为可执行"), t("自检：3 个测试事务")]);
const roleText: Record<string, [string, string]> = {
  get chain(): [string, string] { return [t("改写为串联入口"), "mod"]; },
  get guard(): [string, string] { return [t("新建"), "add"]; },
  get config(): [string, string] { return [t("新建"), "add"]; },
};
</script>

<template>
  <!-- 保存 / 回滚审阅层 -->
  <Dialog :open="kind === 'review'" :title="title" :width="600" :closable="sv.saving === null" :backdrop-close="sv.saving === null" @close="close">
    <template #icon><LoaderCircle v-if="sv.saving !== null" class="spin" /><History v-else-if="rollback" /><ListChecks v-else /></template>
    <p class="dlg-desc" style="margin-bottom: 8px">{{ sv.isRemote ? t("{repo} 的 conf/authz，在 {host} 上", { repo: sv.curRepo ?? "", host: sv.node?.host ?? "" }) : t("{repo} 的 conf/authz", { repo: sv.curRepo ?? "" }) }}</p>
    <div ref="rvBody" class="rv-body">
      <div v-if="sv.previewBusy" class="sv-loading" style="min-height: 120px">{{ t("正在检查…") }}</div>
      <div v-else-if="sv.previewError && !pv" class="note red"><CircleAlert class="ic" /><span>{{ sv.previewError }}</span></div>
      <template v-else-if="pv">
        <div class="sv-sec">{{ rollback ? t("回滚后的变化") : t("保存后的变化") }}<span class="muted">{{ t("{n} 处", { n: changes.length, ctx: "changes" }) }}</span></div>
        <div v-if="changes.length" class="eff">
          <div v-for="c in changes" :key="`${c.repo} ${c.p} ${c.c}`" class="eff-r"><span class="who-s ell" :title="c.c">{{ c.c }}</span><span class="pth ell" :title="c.p">{{ c.p }}</span><span v-if="c.repo === null" class="tag sm mod">{{ t("所有仓库") }}</span><span v-else class="tag sm acl-repo ell" :title="c.repo">{{ t("仅 {repo}", { repo: c.repo }) }}</span><AclCell :cell="c.o" ro /><span class="arr"><ArrowRight /></span><AclCell :cell="c.n" ro /></div>
        </div>
        <div v-else class="sv-fh">{{ t("表格里的格子没有变化。") }}</div>
        <div v-if="touchesAll" class="note warn" style="margin-top: 8px"><TriangleAlert class="ic" /><span>{{ t("标了「所有仓库」的改动写在 [/路径] 里，对 {list} 都生效。", { list: listText(affected) }) }}</span></div>
        <div class="sv-sec">{{ t("文件差异") }}<span class="muted mono">conf/authz</span></div>
        <div class="dif">
          <div v-for="(r, i) in diffRows" :key="i" :class="['dl', r.t]"><span class="g" /><span class="s">{{ r.t === "add" ? "+" : r.t === "del" ? "−" : "" }}</span><span>{{ r.s || " " }}</span></div>
          <div v-if="!diffRows.length" class="dl"><span class="g" /><span class="s" /><span>{{ t("没有差异") }}</span></div>
        </div>
        <template v-if="sv.saving !== null">
          <div class="sv-sec">{{ t("保存步骤") }}</div>
          <div class="chk3">
            <div v-for="(s, i) in STEPS" :key="i" :class="['c3', i < sv.saving ? 'ok in' : i === sv.saving ? 'run' : 'wait']">
              <span class="ci"><Check v-if="i < sv.saving" /><LoaderCircle v-else-if="i === sv.saving" class="spin" /><CircleDot v-else /></span>
              <span class="t">{{ s.t }}<small v-if="s.h" class="mono">{{ s.h }}</small></span>
            </div>
          </div>
        </template>
        <template v-else>
          <div class="sv-sec">{{ t("保存前检查") }}</div>
          <div class="chk3">
            <div :class="['c3 in', pv.valid ? 'ok' : 'bad']">
              <span class="ci"><CircleCheck v-if="pv.valid" /><CircleAlert v-else /></span>
              <span class="t">{{ pv.valid ? t("语法正确") : t("语法有错") }}<small v-if="!pv.valid">{{ pv.validate_output ?? pv.errors.map((e) => t("第 {line} 行：{message}", { line: e.line, message: e.message })).join("\n") }}</small></span>
              <span class="cmd-hint hide-min">svnauthz validate</span>
            </div>
            <div :class="['c3 in', lock ? 'bad' : curLocked ? 'warn' : 'ok']">
              <span class="ci"><CircleAlert v-if="lock" /><TriangleAlert v-else-if="curLocked" /><CircleCheck v-else /></span>
              <span class="t">{{ lock ? t("保存后管理员不能写入 /") : curLocked ? t("{repo} 的 / 没有账号能写（保存前就是这样）", { repo: sv.curRepo ?? "" }) : t("管理员仍能写入 /") }}<small v-if="lock">{{ lockedNames ? t("{names} 的 / 没有任何账号能写。这条检查不通过时不能保存。", { names: lockedNames }) : t("没有任何账号能写入任何路径。这条检查不通过时不能保存。") }}</small></span>
              <span class="cmd-hint hide-min">svnauthz accessof</span>
            </div>
            <div :class="['c3 in', other ? 'warn' : 'ok']">
              <span class="ci"><TriangleAlert v-if="other" /><CircleCheck v-else /></span>
              <span class="t">{{ other ? t("authz 在你打开之后被改过") : t("文件在你打开之后没有被改过") }}<small v-if="other">{{ t("服务器上的文件和你看到的内容不一样。重新载入后，你的改动会重新放上去。") }}</small></span>
              <Btn v-if="other" variant="out" size="xs" @click="sv.reloadForReview()">{{ t("重新载入") }}</Btn>
              <span v-else class="cmd-hint hide-min">sha256</span>
            </div>
          </div>
          <div v-if="sv.isRemote" class="note warn remote-n"><TriangleAlert class="ic" /><span>{{ t("这是 {name}（{host}）上的文件。authz 写错会把整个组锁在外面，而且只能登录服务器手动改回来。", { name: sv.node?.name ?? "", host: sv.node?.host ?? "" }) }}</span></div>
          <p v-if="sv.isRemote" class="rv-foot-n">{{ t("会先备份原文件，写入临时文件校验后整体替换，并重新读取确认。写入在 {host} 上进行，svnserve 在下一次连接时读取新规则，不用重启。", { host: sv.node?.host ?? "" }) }}</p>
          <p v-else class="rv-foot-n">{{ t("保存时先把现在的 authz 备份，再写入临时文件、校验通过后整体替换，不会出现写了一半的文件。svnserve 在下一次连接时读取新规则，不用重启。") }}</p>
          <ErrLine v-if="sv.previewError" :text="sv.previewError" />
        </template>
      </template>
    </div>
    <template #footer>
      <template v-if="sv.saving === null">
        <Btn variant="out" @click="close">{{ t("返回修改") }}</Btn>
        <Btn :variant="lock ? 'red' : 'primary'" :disabled="blocked" @click="save"><History v-if="rollback" class="ic sm inv" /><Check v-else class="ic sm inv" />{{ rollback ? t("回滚") : t("保存") }}</Btn>
      </template>
    </template>
  </Dialog>

  <!-- 保护分支 -->
  <Dialog :open="kind === 'protect'" :title="t('保护分支')" :width="600" :icon="ShieldCheck" @close="close">
    <p class="dlg-desc">{{ t("只让管理员改 {target} 根目录。合并要改根目录上的合并信息（svn:mergeinfo），普通账号会被拦下。", { target }) }}</p>
    <div class="rv-body">
      <div class="sv-form">
        <div class="two">
          <div class="field"><label class="label" for="pt-target">{{ t("要保护的目录") }}</label><input id="pt-target" v-model="target" class="input mono" type="text" spellcheck="false" /></div>
          <div class="field">
            <label class="label" for="pt-admin">{{ t("管理员组") }}</label>
            <select id="pt-admin" v-model="adminGroup" class="input mono"><option v-for="g in groups" :key="g.name" :value="g.name">{{ t("@{name}（{members}）", { name: g.name, members: listText(g.members) }) }}</option></select>
          </div>
        </div>
        <div class="field">
          <span class="label">{{ t("受限制的组") }}</span>
          <div class="pu-g"><span v-for="g in restricted" :key="g" class="gchip">@{{ g }}</span><span class="muted" style="font-size: 12px; align-self: center; margin-left: 4px">{{ restricted.length ? t("现在对 {target} 有读写的组，会变成只读。", { target }) : t("现在没有别的组对 {target} 有读写。", { target }) }}</span></div>
        </div>
        <div class="field">
          <span class="label">{{ t("受限制的组还能提交的位置") }}</span>
          <div class="seg" style="align-self: flex-start" role="group">
            <button type="button" :class="{ on: mode === 'sub' }" @click="mode = 'sub'">{{ t("{target} 下面的目录和文件", { target }) }}</button>
            <button type="button" :class="{ on: mode === 'whole' }" @click="mode = 'whole'">{{ t("整个 {name} 只读", { name: target.replace(/^\//, "") }) }}</button>
          </div>
          <template v-if="mode === 'sub'">
            <div v-if="subDirs.length" class="ck-row" style="margin-top: 4px">
              <button v-for="d in subDirs" :key="d.path" type="button" :class="['ckl', { on: writable.includes(d.name) }]" role="checkbox" :aria-checked="writable.includes(d.name)" @click="toggleDir(d.name)"><span :class="['cb', { on: writable.includes(d.name) }]"><Check class="ic" /></span><Folder class="ic sm" /><span class="mono">{{ d.name }}</span></button>
            </div>
            <span v-if="treeBusy" class="sv-fh">{{ t("正在读取 {target} 下面的目录…", { target }) }}</span>
            <span v-else-if="treeError" class="sv-fe"><CircleAlert />{{ treeError }}</span>
            <span v-else-if="!subDirs.length" class="sv-fh">{{ t("{target} 下面还没有目录，受限制的组暂时哪里都不能提交。要让他们提交，先让管理员在里面建好目录。", { target }) }}</span>
            <span v-else class="sv-fh">{{ t("从 svnlook tree 读到的 {target} 第一层目录。勾选的每一项会生成一条受限制的组读写的规则。", { target }) }}</span>
          </template>
          <span v-else class="sv-fh">{{ t("受限制的组只能在 branches 里提交，{target} 上的所有改动都由管理员合并进来。", { target }) }}</span>
        </div>
      </div>
      <div class="sv-sec">{{ t("会加入权限的规则") }}<span class="muted">{{ t("先加到表格里，保存前还会预览差异") }}</span></div>
      <div v-if="sv.protectBusy && !sv.protectPreview" class="sv-fh">{{ t("正在生成…") }}</div>
      <div class="dif">
        <div v-for="(l, i) in addedRules" :key="i" class="dl add"><span class="g" /><span class="s">+</span><span>{{ l || " " }}</span></div>
        <div v-if="!addedRules.length" class="dl"><span class="g" /><span class="s" /><span>{{ sv.protectPreview ? t("没有新增的规则（已经是这样了）") : "…" }}</span></div>
      </div>
      <div v-if="protectDiffBad" class="note red" style="margin-top: 8px"><CircleAlert class="ic" /><span>{{ t("这样生成的规则没有通过检查（语法或管理员写入），先调整上面的选择。") }}</span></div>
      <div class="sv-sec">{{ t("副作用") }}</div>
      <div v-for="(s, i) in sv.protectPreview?.side_effects ?? []" :key="i" class="note warn"><TriangleAlert class="ic" /><span>{{ s }}</span></div>
      <p class="rv-foot-n">{{ t("普通账号需要改 {target} 根目录？改用钩子「只允许管理员合并」，它只拦合并，不拦别的改动。", { target }) }}<button type="button" class="sv-lnk" @click="sv.dlg = null; sv.tab = 'hook'">{{ t("去配置钩子") }}</button></p>
    </div>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :disabled="!sv.protectPreview || protectDiffBad" @click="sv.applyProtect()"><Check class="ic sm inv" />{{ t("加入权限改动") }}</Btn></template>
  </Dialog>

  <!-- 安装钩子 -->
  <Dialog :open="kind === 'hookInstall'" :title="sv.hookStep !== null ? t('正在安装钩子') : t('安装钩子：只允许管理员合并')" :width="600" :closable="sv.hookStep === null" :backdrop-close="sv.hookStep === null" @close="close">
    <template #icon><LoaderCircle v-if="sv.hookStep !== null" class="spin" /><ShieldCheck v-else /></template>
    <p class="dlg-desc" style="margin-bottom: 8px">{{ sv.isRemote ? t("{repo} 的 hooks 目录，在 {host} 上", { repo: sv.curRepo ?? "", host: sv.node?.host ?? "" }) : t("{repo} 的 hooks 目录", { repo: sv.curRepo ?? "" }) }}</p>
    <div class="rv-body">
      <div class="sv-sec">{{ t("会改动的文件") }}</div>
      <div class="eff">
        <div v-for="f in hookFiles" :key="f.name" class="eff-r"><span class="mono" style="width: 210px; flex: none">{{ f.name }}</span><span :class="['tag sm', roleText[f.role]?.[1] ?? 'add']">{{ roleText[f.role]?.[0] ?? t("新建") }}</span></div>
        <p v-if="sv.hookPv?.existing_sample" class="dlg-desc">{{ t("现在的 pre-commit 是原样的 SVN 示例：只备份，不再运行。") }}</p>
        <div v-else-if="sv.hookPv?.existing_pre_commit" class="eff-r"><span class="mono" style="width: 210px; flex: none">pre-commit.local</span><span class="tag add sm">{{ t("新建") }}</span><span class="muted ell" style="font-size: 12px">{{ t("原来的 pre-commit 内容，原样复制；原文件会先备份") }}</span></div>
      </div>
      <template v-if="sv.hookStep !== null">
        <div class="sv-sec">{{ t("进度") }}</div>
        <div class="chk3">
          <div v-for="(x, i) in HOOK_STEPS" :key="i" :class="['c3', i < (sv.hookStep ?? 0) ? 'ok in' : i === sv.hookStep ? 'run' : 'wait']">
            <span class="ci"><Check v-if="i < (sv.hookStep ?? 0)" /><LoaderCircle v-else-if="i === sv.hookStep" class="spin" /><CircleDot v-else /></span>
            <span class="t">{{ x }}<small v-if="i === 3 && i === sv.hookStep">{{ t("正在用 svnmucc 以测试账号提交到 file:// 地址") }}</small></span>
          </div>
        </div>
      </template>
      <template v-else>
        <div v-if="sv.isRemote" class="note warn remote-n"><TriangleAlert class="ic" /><span>{{ t("会改动 {host} 上的 hooks 目录。原来的文件先备份，写入临时文件校验后整体替换，并重新读取确认。", { host: sv.node?.host ?? "" }) }}</span></div>
        <p class="rv-foot-n"><T k="安装后立刻自检：用 svnmucc 以测试账号向 {url} 地址提交 3 个测试事务，看钩子会不会按预期拒绝或放行。测试事务都会被拒绝，不会产生新版本。"><template #url><span class="mono">file://</span></template></T></p>
      </template>
      <ErrLine v-if="sv.hookError" :text="sv.hookError" style="margin-top: 8px" />
    </div>
    <template #footer>
      <template v-if="sv.hookStep === null"><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" @click="sv.installHook()"><ShieldCheck class="ic sm inv" />{{ t("安装并自检") }}</Btn></template>
    </template>
  </Dialog>
</template>
