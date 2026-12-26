<script setup lang="ts">
import { sentences } from "./sentences";
import { T } from "../../i18n/T";
import { ChevronRight, CircleAlert, CopyPlus, Database, Ellipsis, File, Folder, Globe, History, Info, Key, KeyRound, Plus, ShieldCheck, Trash2, User, UserPlus, Users, X, Download } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import { avHue, avTxt } from "../../utils/avatar";
import { useCopyPermsStore } from "../../stores/copyPerms";
import { usePeopleStore } from "../../stores/people";
import { parentOf, useServerStore, type Cell } from "../../stores/server";
import { relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import AclCell from "./AclCell.vue";
import SvSkeleton from "./SvSkeleton.vue";
import PopMenu, { type PopItem } from "./PopMenu.vue";
import { listText, t, type LiveText } from "../../i18n";

const sv = useServerStore();
const copyPerms = useCopyPermsStore();
const u = computed(() => sv.users);
const VIEWS = computed(() => [
  { value: "users" as const, label: u.value ? t("用户 {n}", { n: u.value.users.length }) : t("用户") },
  { value: "groups" as const, label: u.value ? t("组 {n}", { n: u.value.groups.length }) : t("组") },
]);
// 账号和密码在 passwd，组在 authz 的 [groups]：按两个文件实际的共用情况分别说；权限规则跟右侧的范围走。
const sharedNote = computed(() => {
  const groupsIn = (sv.snapshot?.shared_by?.length ? sv.snapshot.shared_by : u.value?.authz.used_by) ?? [];
  const accountsIn = u.value?.passwd.used_by ?? [];
  const say = (what: string, names: string[]) => t("{what}由这 {n} 个仓库共用：{list}。", { what, n: names.length, list: listText(names) });
  const scoped = t("权限规则按右侧选的范围生效。");
  const g = groupsIn.length > 1;
  const a = accountsIn.length > 1;
  if (g && a && [...groupsIn].sort().join("/") === [...accountsIn].sort().join("/")) return sentences(say(t("账号、密码和组"), accountsIn), t("改它们会影响全部；"), scoped);
  const parts = [a ? say(t("账号和密码"), accountsIn) : "", g ? say(t("组"), groupsIn) : ""].filter(Boolean);
  return parts.length ? sentences(...parts, g ? sentences(t("改它们会影响共用的仓库；"), scoped) : t("改它们会影响共用的仓库。")) : "";
});

async function guard(fn: () => Promise<unknown>, title: LiveText) {
  try {
    await fn();
  } catch (e) {
    sv.failPod("srv-err", title, e);
  }
}
const leave = (user: string, g: string) => guard(() => sv.setMembers(g, (u.value?.groups.find((x) => x.name === g)?.members ?? []).filter((m) => m !== user)), () => t("没能移出组"));
const joinItems = (user: string): PopItem[] => (u.value?.groups ?? []).filter((g) => !g.members.includes(user)).map((g) => ({ key: g.name, label: `@${g.name}`, icon: Users }));
const join = (user: string, g: string) => guard(() => sv.setMembers(g, [...(u.value?.groups.find((x) => x.name === g)?.members ?? []), user]), () => t("没能加入组"));
const addMemberItems = (g: string): PopItem[] => (u.value?.users ?? []).filter((x) => !(u.value?.groups.find((y) => y.name === g)?.members ?? []).includes(x.name)).map((x) => ({ key: x.name, label: x.name, icon: User }));
const dropMember = (g: string, m: string) => guard(() => sv.setMembers(g, (u.value?.groups.find((x) => x.name === g)?.members ?? []).filter((x) => x !== m)), () => t("没能移出成员"));
const delGroup = (g: string) => guard(() => sv.removeGroup(g), () => t("没能删除组"));

// ---- 权限表 ----
const selUser = computed(() => (sv.selPerson && !sv.selPerson.startsWith("@") && u.value?.users.some((x) => x.name === sv.selPerson) ? sv.selPerson : null));
// `[/path]` 的规则所有仓库共用：这个仓库里没有的路径默认收起（本仓库自己写了规则的、刚添加的照常列出）。
const gone = (p: string) => sv.scope === "repo" && p !== "/" && sv.pathKinds?.[p] === null;
const ownSection = (p: string) => [sv.workParsed, sv.snapshot?.parsed].some((x) => x?.sections.some((s) => s.repo === sv.curRepo && s.path === p));
const folded = computed(() => sv.paths.filter((p) => gone(p) && !ownSection(p) && !sv.extraPaths.includes(p)));
const showFolded = ref(false);
watch(() => sv.curRepo, () => (showFolded.value = false));
/** 路径文字和缩进都相对同一段里已列出的上级；`/` 不算一级。 */
function nest(list: string[]) {
  return list.map((p) => {
    const up = list.filter((a) => a !== "/" && p.startsWith(`${a}/`));
    const near = up.reduce((n, a) => Math.max(n, a.length), 0);
    return { p, depth: up.length, label: p.slice(near) };
  });
}
const rows = computed(() => [...nest(sv.paths.filter((p) => !folded.value.includes(p))), ...(showFolded.value ? nest(folded.value) : [])]);
const readOnlyColumn = (c: string) => c.startsWith("&") || c.startsWith("~");
const colSub = (c: string) => {
  if (c === "*") return t("所有人");
  if (c.startsWith("@")) return t("{n} 人", { n: u.value?.groups.find((g) => `@${g.name}` === c)?.members.length ?? 0 });
  if (readOnlyColumn(c)) return t("在原文里改");
  if (c === "$authenticated") return t("登录的账号");
  if (c === "$anonymous") return t("匿名访问");
  return t("个人");
};
const scopeOpts = computed(() => [
  { value: "repo" as const, label: t("仅 {repo}", { repo: sv.curRepo ?? "" }) },
  { value: "all" as const, label: t("所有仓库") },
]);
function setScope(v: string) {
  sv.scope = v === "all" ? "all" : "repo";
}
/** Repositories that read this authz file: a `[/path]` rule applies to each. */
const usedBy = computed(() => {
  const used = sv.snapshot?.shared_by?.length ? sv.snapshot.shared_by : (u.value?.authz.used_by ?? []);
  return used.length ? used : sv.repos.map((r) => r.name);
});
const hasGlobal = (p: string) => p !== "/" && !!sv.workParsed?.sections.some((s) => s.repo === null && s.path === p && s.rules.length);
const rowItems = computed<PopItem[]>(() => [{ key: "move", label: t("改成只对 {repo} 生效", { repo: sv.curRepo ?? "" }), sub: t("其他仓库不再用这一段的规则") }]);
const moveRow = (p: string) => guard(() => sv.moveToRepo(p), () => t("没能改成只对这个仓库生效"));
const tableEl = ref<HTMLElement | null>(null);
async function ownColumn(name: string) {
  sv.addPrincipal(name);
  await nextTick();
  tableEl.value?.querySelector(`th[data-col="${CSS.escape(name)}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
}
const morph = ref("");
function cellItems(p: string, c: string): PopItem[] {
  const cur = sv.cellOf(p, c);
  const up = parentOf(p) ? sv.cellOf(parentOf(p) as string, c) : null;
  const own = sv.ownRule(p, c);
  const ITEMS: [string, string, string, string][] = [
    ["rw", t("读写"), t("可以检出、提交"), "1"],
    ["r", t("只读"), t("可以检出、看历史，不能提交"), "2"],
    ["no", t("无权限"), t("看不到这个目录"), "3"],
  ];
  const out: PopItem[] = [{ type: "head", label: t("{who} 在 {path}", { who: c, path: p }) }];
  for (const [k, l, s, h] of ITEMS) out.push({ key: k, label: l, sub: s, hint: h, on: own && (k === "no" ? cur.v === "" : cur.v === k) });
  // What applies once this view's own rule is gone: in one repository, a global rule at the same path comes first.
  const global = sv.scope === "repo" ? sv.workParsed?.sections.find((s) => s.repo === null && s.path === p)?.rules.find((r) => r.principal === c) : undefined;
  const NAMES: Record<string, string> = { rw: t("读写"), r: t("只读"), "": t("无权限") };
  if (global) {
    if (own) out.push({ type: "sep" }, { key: "inh", label: t("去掉本仓库的规则"), sub: t("改按所有仓库的规则：{access}", { access: NAMES[global.access] }), hint: "0" });
  } else if (p !== "/") out.push({ type: "sep" }, { key: "inh", label: t("跟随上级目录"), sub: t("{path} 上是{access}，删除这一条", { path: up?.from ?? "/", access: up ? NAMES[up.v] : t("无权限") }), hint: "0", on: !own });
  return out;
}
async function pickCell(p: string, c: string, k: string) {
  morph.value = `${p}\u0000${c}`;
  window.setTimeout(() => (morph.value = ""), 400);
  await guard(() => sv.setCell(p, c, k === "inh" ? null : k === "no" ? "" : (k as "rw" | "r")), () => t("没能改这一格"));
}
const effCell = (p: string): Cell => sv.effective[p] ?? { v: "", inh: true, from: null };

// ---- 原文 ----
const rawText = computed({ get: () => sv.workText, set: (t: string) => void sv.setWorkText(t) });
const lines = computed(() => sv.workText.split("\n"));
const errLines = computed(() => new Set((sv.rawParse?.errors ?? []).map((e) => e.line)));
const firstErr = computed(() => sv.rawParse?.errors[0] ?? null);
const gut = ref<HTMLElement | null>(null);
const hlEl = ref<HTMLElement | null>(null);
function onScroll(e: Event) {
  const ta = e.target as HTMLElement;
  if (gut.value) gut.value.scrollTop = ta.scrollTop;
  if (hlEl.value) {
    hlEl.value.scrollTop = ta.scrollTop;
    hlEl.value.scrollLeft = ta.scrollLeft;
  }
}

// 语法高亮：段头、组名、权限值、注释。每行拆成带类名的片段，文字由文本框叠在上面编辑。
interface Tok { t: string; c: string }
function tokenize(line: string, inGroups: boolean): Tok[] {
  if (/^\s*[#;]/.test(line)) return [{ t: line, c: "cm" }];
  const sec = line.match(/^(\s*)(\[)([^\]]*)(\])(.*)$/);
  if (sec) return [{ t: sec[1] + sec[2], c: "pn" }, { t: sec[3], c: "sec" }, { t: sec[4] + sec[5], c: "pn" }];
  const kv = line.match(/^(\s*)([^=]*?)(\s*)(=)(\s*)(.*)$/);
  if (!kv) return [{ t: line, c: "" }];
  const [, lead, key, gap, eq, gap2, val] = kv;
  const out: Tok[] = [{ t: lead, c: "" }];
  if (inGroups) out.push({ t: key, c: "grp" }, { t: gap + eq + gap2, c: "pn" }, { t: val, c: "mem" });
  else {
    out.push({ t: key, c: key.startsWith("@") ? "grp" : key === "*" || key.startsWith("$") || key.startsWith("~") ? "spc" : "usr" });
    out.push({ t: gap + eq + gap2, c: "pn" });
    const v = val.trim();
    out.push({ t: val, c: v === "rw" ? "rw" : v === "r" ? "ro" : "" });
  }
  return out.filter((x) => x.t !== "");
}
const hlLines = computed(() => {
  let inGroups = false;
  return lines.value.map((l) => {
    const m = l.match(/^\s*\[([^\]]*)\]/);
    if (m) inGroups = m[1].trim() === "groups";
    return tokenize(l, inGroups);
  });
});
const guessFix = computed(() => {
  const m = firstErr.value?.message.match(/group '?@?([\w.-]+)'?/i);
  if (!m) return null;
  const known = (sv.workParsed?.groups ?? []).map((g) => g.name);
  const near = known.find((g) => g.startsWith(m[1]) || m[1].startsWith(g));
  return near ? { from: m[1], to: near } : null;
});
function applyFix() {
  const f = guessFix.value;
  if (f) void sv.setWorkText(sv.workText.replace(new RegExp(`@${f.from}\\b`, "g"), `@${f.to}`));
}
const viewOpts = computed(() => [
  { value: "table" as const, label: t("表格"), disabled: sv.rawErrors.length > 0 },
  { value: "raw" as const, label: t("原文") },
]);

const bakItems = computed<PopItem[]>(() => [
  { type: "head", label: t("authz 的备份") },
  ...(sv.backupsAuthz.length ? sv.backupsAuthz.slice(0, 3) : []).map((b) => ({ key: b.id, label: b.time ? relativeDateTime(new Date(b.time * 1000).toISOString()) : b.id, sub: b.id, icon: History })),
  ...(sv.backupsAuthz.length ? [] : [{ label: t("还没有备份"), disabled: true } as PopItem]),
  { type: "sep" },
  { label: t("备份都在 conf/.opensvn-backup/"), sub: t("每个文件保留最近 20 份"), disabled: true },
]);
const pickBak = (id: string) => void sv.openReview({ id, time: sv.backupsAuthz.find((b) => b.id === id)?.time ?? null });
watch(() => sv.selPerson, () => void sv.loadEffective());

// 从「账号与权限」跳过来：权限表读好后选中那个账号，只滚动账号列表
const people = usePeopleStore();
const listEl = ref<HTMLElement | null>(null);
watch(
  () => [people.jump, sv.curRepo, !!sv.users, !!sv.snapshot] as const,
  async () => {
    const j = people.jump;
    if (!j || j.repo !== sv.curRepo || !sv.users || !sv.snapshot) return;
    people.jump = null;
    sv.peopleView = "users";
    if (sv.selPerson !== j.user) sv.selectPerson(j.user);
    await nextTick();
    const list = listEl.value;
    const row = list?.querySelector<HTMLElement>(".pu.cur");
    if (list && row) list.scrollTop += row.getBoundingClientRect().top - list.getBoundingClientRect().top - 40;
  },
  { immediate: true },
);
</script>

<template>
  <!-- 人员栏 -->
  <div class="paper ppl">
    <div class="ph">
      <Seg v-model="sv.peopleView" :options="VIEWS" />
      <span class="sp" />
      <Btn variant="out" size="sm" icon :title="sv.peopleView === 'users' ? t('新建用户') : t('新建组')" :aria-label="sv.peopleView === 'users' ? t('新建用户') : t('新建组')" @click="sv.dlg = { kind: sv.peopleView === 'users' ? 'userAdd' : 'groupAdd' }">
        <UserPlus v-if="sv.peopleView === 'users'" class="ic" /><Plus v-else class="ic" />
      </Btn>
    </div>
    <div ref="listEl" class="pl-scroll">
      <SvSkeleton v-if="!u" kind="people" />
      <template v-else-if="sv.peopleView === 'users'">
        <div v-for="x in u?.users ?? []" :key="x.name" :class="['pu', { cur: sv.selPerson === x.name, disabled: x.disabled }]">
          <div class="pu-r" role="button" tabindex="0" @click="sv.selectPerson(x.name)" @keydown.enter="sv.selectPerson(x.name)">
            <span class="sv-av" :style="{ '--ah': avHue(x.name) }">{{ avTxt(x.name) }}</span>
            <span class="pu-t"><b>{{ x.name }}</b><span>{{ x.groups.length ? listText(x.groups.map((g) => `@${g}`)) : t("不在任何组里") }}</span></span>
            <span v-if="x.disabled" class="tag sm neu">{{ t("已停用") }}</span>
          </div>
          <div class="pu-x"><div><div class="pu-xi">
            <div class="pu-g">
              <span v-for="g in x.groups" :key="g" class="gchip">@{{ g }}<span class="x" role="button" :title="t('移出 @{group}', { group: g })" @click="leave(x.name, g)"><X /></span></span>
              <PopMenu v-if="joinItems(x.name).length" :items="joinItems(x.name)" :width="200" @pick="(g) => join(x.name, g)">
                <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />{{ t("加入组") }}</button></template>
              </PopMenu>
            </div>
            <div class="pu-acts">
              <Btn variant="out" size="xs" @click="sv.dlg = { kind: 'userReset', user: x.name }"><KeyRound class="ic" />{{ t("重置密码") }}</Btn>
              <Btn variant="out" size="xs" @click="sv.dlg = { kind: 'connect', user: x.name }"><Download class="ic" />{{ t("连接客户端") }}</Btn>
              <Btn variant="ghost" size="xs" class="red-t" @click="sv.dlg = { kind: 'userDel', user: x.name }"><Trash2 class="ic" />{{ t("删除") }}</Btn>
            </div>
          </div></div></div>
        </div>
        <div v-if="!u?.users.length" class="li"><span class="t"><span>{{ t("还没有用户。点右上角的按钮新建第一个。") }}</span></span></div>
      </template>
      <template v-else>
        <div v-for="g in u?.groups ?? []" :key="g.name" :class="['pu', { cur: sv.selPerson === `@${g.name}` }]">
          <div class="pu-r" role="button" tabindex="0" @click="sv.selectPerson(`@${g.name}`)" @keydown.enter="sv.selectPerson(`@${g.name}`)">
            <span class="sv-av g"><Users /></span>
            <span class="pu-t"><b>@{{ g.name }}</b><span>{{ t("{n} 位成员", { n: g.members.length }) }}</span></span>
          </div>
          <div class="pu-x"><div><div class="pu-xi">
            <div class="pu-g">
              <span v-for="m in g.members" :key="m" class="gchip">{{ m }}<span class="x" role="button" :title="t('移出')" @click="dropMember(g.name, m)"><X /></span></span>
              <PopMenu v-if="addMemberItems(g.name).length" :items="addMemberItems(g.name)" :width="200" @pick="(m) => guard(() => sv.setMembers(g.name, [...g.members, m]), t('没能添加成员'))">
                <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />{{ t("添加成员") }}</button></template>
              </PopMenu>
            </div>
            <div class="pu-acts"><Btn variant="ghost" size="xs" class="red-t" @click="delGroup(g.name)"><Trash2 class="ic" />{{ t("删除组") }}</Btn></div>
          </div></div></div>
        </div>
      </template>
    </div>
    <div v-if="sharedNote" class="note shared"><Info class="ic" /><span>{{ sharedNote }}</span></div>
    <div v-if="sv.peopleView === 'users' && u?.plain_text_passwords" class="plain">
      <div class="note"><Key class="ic" /><span><b>{{ t("密码以明文保存") }}</b>{{ t("passwd 里的密码按原样存放，能读这个文件的人都看得到。") }}</span></div>
    </div>
  </div>

  <!-- 权限栏 -->
  <div :class="['paper acl', { locked: sv.saving !== null }]" style="flex: 1; min-width: 0">
    <div class="ph">
      <h3>{{ t("权限") }}</h3>
      <Seg :model-value="sv.rawMode ? 'raw' : 'table'" :options="viewOpts" @update:model-value="(v) => sv.setRaw(v === 'raw')" />
      <span class="sp" />
      <Btn variant="out" size="sm" :disabled="!sv.snapshot || !u" @click="copyPerms.start()"><CopyPlus class="ic sm" />{{ t("复制到其他仓库…") }}</Btn>
      <Btn variant="out" size="sm" @click="sv.dlg = { kind: 'protect' }"><ShieldCheck class="ic sm" />{{ t("保护分支…") }}</Btn>
      <PopMenu :items="bakItems" align="right" :width="300" @open="sv.openBackups()" @pick="pickBak">
        <template #default="{ toggle }"><Btn variant="out" size="sm" icon :title="t('备份与回滚')" :aria-label="t('备份与回滚')" data-acl-baks @click="toggle"><History class="ic" /></Btn></template>
      </PopMenu>
    </div>

    <template v-if="sv.rawMode">
      <div v-if="firstErr" class="ed-err">
        <CircleAlert />
        <span><b>{{ t("第 {line} 行有错", { line: firstErr.line }) }}</b><span class="mono">{{ firstErr.message }}</span><span style="display: block; margin-top: 3px; color: var(--ink-2)">{{ t("改对之前不能保存，也不能切回表格。") }}</span></span>
        <Btn v-if="guessFix" variant="out" size="xs" @click="applyFix">{{ t("改成 @{name}", { name: guessFix.to }) }}</Btn>
      </div>
      <div v-else class="mx-leg top"><Info />{{ t("直接编辑原文，保存前同样会预览差异、校验语法；切回表格时按原文重新解析。") }}</div>
      <div class="ed-wrap">
        <div ref="gut" class="ed-gut" aria-hidden="true"><div v-for="(_, i) in lines" :key="i" :class="{ bad: errLines.has(i + 1) }">{{ i + 1 }}</div></div>
        <div ref="hlEl" class="ed-hl mono" aria-hidden="true"><div v-for="(toks, i) in hlLines" :key="i" class="ed-hl-l"><span v-for="(k, j) in toks" :key="j" :class="k.c ? `tk-${k.c}` : undefined">{{ k.t }}</span>{{ toks.length ? "" : " " }}</div></div>
        <textarea v-model="rawText" class="ed-ta" spellcheck="false" autocapitalize="off" :aria-label="t('authz 原文')" @scroll="onScroll" />
      </div>
    </template>

    <template v-else>
      <div class="me-strip acl-scope">
        <Seg :model-value="sv.scope" :options="scopeOpts" @update:model-value="(v) => setScope(String(v))" />
        <span v-if="sv.scope === 'repo'"><T k="改动只写进 {section}，带 {icon} 的格子是所有仓库共用的规则。"><template #section><span class="mono">[{{ sv.curRepo }}:/{{ t("路径", { ctx: "placeholder" }) }}]</span></template><template #icon><Globe class="ic xs" /></template></T></span>
        <span v-else><T k="改动写进 {section}，对 {n} 个仓库生效：{list}。" :params="{ n: usedBy.length, list: listText(usedBy) }"><template #section><span class="mono">{{ t("[/路径]") }}</span></template></T></span>
      </div>
      <div v-if="selUser" class="me-strip">
        <User class="ic sm" /><span><T k="右侧一列是 {user} 在 {repo} 的实际权限：{groups}，同一路径的多条规则取最大，越具体的路径越优先。" :params="{ repo: sv.curRepo ?? '', groups: listText(sv.groupsOf(selUser).map((g) => `@${g}`)) || t('不在任何组里') }"><template #user><b>{{ selUser }}</b></template></T></span>
        <span class="sp" />
        <Btn v-if="!sv.columns.includes(selUser)" variant="out" size="xs" @click="ownColumn(selUser)"><UserPlus class="ic sm" />{{ t("单独给 TA 设权限") }}</Btn>
        <span class="cmd-hint hide-min">svnauthz accessof</span>
      </div>
      <SvSkeleton v-if="!sv.snapshot || !sv.pathKinds" kind="matrix" />
      <div v-else ref="tableEl" class="acl-scroll">
        <table class="mx">
          <thead>
            <tr>
              <th>{{ t("路径") }}</th>
              <th v-for="c in sv.columns" :key="c" :data-col="c"><div class="who-h"><b :title="c">{{ c }}</b><span>{{ colSub(c) }}</span></div></th>
              <th v-if="selUser" class="me"><div class="who-h"><b :title="selUser">{{ selUser }}</b><span>{{ t("实际权限") }}</span></div></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in rows" :key="r.p" :class="{ fresh: sv.freshPaths.includes(r.p) }">
              <td>
                <div class="path-c">
                  <span class="acl-name" :style="{ paddingLeft: `${Math.min(r.depth, 4) * 16}px` }">
                    <span class="path" :title="r.p"><Database v-if="r.p === '/'" /><File v-else-if="sv.pathKinds?.[r.p] === 'file'" /><Folder v-else /><span class="ell">{{ r.label }}</span></span>
                    <span v-if="gone(r.p)" class="tag sm neu">{{ t("仓库里没有") }}</span>
                  </span>
                  <PopMenu v-if="hasGlobal(r.p)" :items="rowItems" :width="270" @pick="moveRow(r.p)">
                    <template #default="{ toggle }"><Btn variant="ghost" size="xs" icon :title="t('{path} 有所有仓库共用的规则', { path: r.p })" :aria-label="t('{path} 的更多操作', { path: r.p })" @click="toggle"><Ellipsis class="ic sm" /></Btn></template>
                  </PopMenu>
                </div>
              </td>
              <td v-for="c in sv.columns" :key="c">
                <AclCell v-if="readOnlyColumn(c)" :cell="sv.cellOf(r.p, c)" :changed="sv.changedCell(r.p, c)" ro />
                <PopMenu v-else :items="cellItems(r.p, c)" :width="260" @pick="(k) => pickCell(r.p, c, k)">
                  <template #default="{ toggle, open }"><AclCell :cell="sv.cellOf(r.p, c)" :changed="sv.changedCell(r.p, c)" :open="open" :morph="morph === `${r.p}\u0000${c}`" :data-cell="`${r.p} ${c}`" @click="toggle" /></template>
                </PopMenu>
              </td>
              <td v-if="selUser" class="me"><AclCell :cell="effCell(r.p)" ro /></td>
            </tr>
          </tbody>
        </table>
        <div v-if="folded.length" class="acl-folded"><Btn variant="link" size="xs" :aria-expanded="showFolded" @click="showFolded = !showFolded"><ChevronRight :class="['ic sm', { open: showFolded }]" />{{ t("另有 {n} 个所有仓库共用的路径，{repo} 里没有", { n: folded.length, repo: sv.curRepo ?? "" }) }}</Btn></div>
        <div style="padding: 8px 10px"><Btn variant="link" size="xs" @click="sv.dlg = { kind: 'addPath' }"><Plus class="ic sm" />{{ t("添加路径") }}</Btn></div>
        <div class="mx-leg">
          <span class="l"><AclCell :cell="{ v: 'rw', inh: false, from: null }" ro /><AclCell :cell="{ v: 'r', inh: false, from: null }" ro /><AclCell :cell="{ v: '', inh: false, from: null }" ro />{{ t("写明的规则") }}</span>
          <span class="l"><AclCell :cell="{ v: 'r', inh: true, from: '/' }" ro />{{ t("跟随上级目录") }}</span>
          <span v-if="sv.scope === 'repo'" class="l"><Globe class="ic xs" />{{ t("来自所有仓库的规则") }}</span>
          <span class="l"><i class="dot" style="background: var(--c-mod)" />{{ t("改过，还没保存") }}</span>
        </div>
      </div>
    </template>
  </div>
</template>
