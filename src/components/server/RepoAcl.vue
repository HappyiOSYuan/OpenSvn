<script setup lang="ts">
import { CircleAlert, Database, File, Folder, History, Info, Key, KeyRound, Plus, ShieldCheck, Trash2, User, UserPlus, Users, X, Download } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { toCommandError } from "../../api/svn";
import { parentOf, useServerStore, type Cell } from "../../stores/server";
import { usePodStore } from "../../stores/pod";
import { relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import AclCell from "./AclCell.vue";
import PopMenu, { type PopItem } from "./PopMenu.vue";

const sv = useServerStore();
const pod = usePodStore();
const u = computed(() => sv.users);
const avHue = (s: string) => {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360;
  return [20, 60, 140, 200, 250, 290, 330][h % 7];
};
const avTxt = (s: string) => s.replace(/[^a-z]/gi, " ").trim().split(/\s+/).map((x) => x[0]).join("").slice(0, 2).toUpperCase() || s.slice(0, 2).toUpperCase();
const VIEWS = computed(() => [
  { value: "users" as const, label: `用户 ${u.value?.users.length ?? 0}` },
  { value: "groups" as const, label: `组 ${u.value?.groups.length ?? 0}` },
]);
const sharedNote = computed(() => {
  const used = (sv.snapshot?.shared_by?.length ? sv.snapshot.shared_by : u.value?.authz.used_by) ?? [];
  const pw = u.value?.passwd.used_by ?? [];
  const names = used.length > 1 ? used : pw.length > 1 ? pw : [];
  return names.length > 1 ? `这个文件也被 ${names.length} 个仓库使用：${names.join("、")}。改动会影响全部。` : "";
});

async function guard(fn: () => Promise<unknown>, title: string) {
  try {
    await fn();
  } catch (e) {
    pod.result({ id: "srv-err", wcPath: null, tone: "err", title, sub: toCommandError(e).message.split("\n")[0].slice(0, 140) });
  }
}
const leave = (user: string, g: string) => guard(() => sv.setMembers(g, (u.value?.groups.find((x) => x.name === g)?.members ?? []).filter((m) => m !== user)), "没能移出组");
const joinItems = (user: string): PopItem[] => (u.value?.groups ?? []).filter((g) => !g.members.includes(user)).map((g) => ({ key: g.name, label: `@${g.name}`, icon: Users }));
const join = (user: string, g: string) => guard(() => sv.setMembers(g, [...(u.value?.groups.find((x) => x.name === g)?.members ?? []), user]), "没能加入组");
const addMemberItems = (g: string): PopItem[] => (u.value?.users ?? []).filter((x) => !(u.value?.groups.find((y) => y.name === g)?.members ?? []).includes(x.name)).map((x) => ({ key: x.name, label: x.name, icon: User }));
const dropMember = (g: string, m: string) => guard(() => sv.setMembers(g, (u.value?.groups.find((x) => x.name === g)?.members ?? []).filter((x) => x !== m)), "没能移出成员");
const delGroup = (g: string) => guard(() => sv.removeGroup(g), "没能删除组");

// ---- 权限表 ----
const selUser = computed(() => (sv.selPerson && !sv.selPerson.startsWith("@") && u.value?.users.some((x) => x.name === sv.selPerson) ? sv.selPerson : null));
const rows = computed(() => sv.paths.map((p) => ({ p, depth: p === "/" ? 0 : p.split("/").length - 2 })));
const gcount = (c: string) => (c === "*" ? "所有人" : `${u.value?.groups.find((g) => `@${g.name}` === c)?.members.length ?? 0} 人`);
const morph = ref("");
function cellItems(p: string, c: string): PopItem[] {
  const cur = sv.cellOf(p, c);
  const up = parentOf(p) ? sv.cellOf(parentOf(p) as string, c) : null;
  const own = !cur.inh;
  const ITEMS: [string, string, string, string][] = [
    ["rw", "读写", "可以检出、提交", "1"],
    ["r", "只读", "可以检出、看历史，不能提交", "2"],
    ["no", "无权限", "看不到这个目录", "3"],
  ];
  const out: PopItem[] = [{ type: "head", label: `${c} 在 ${p}` }];
  for (const [k, l, s, h] of ITEMS) out.push({ key: k, label: l, sub: s, hint: h, on: own && (k === "no" ? cur.v === "" : cur.v === k) });
  if (p !== "/") out.push({ type: "sep" }, { key: "inh", label: "跟随上级目录", sub: `${up?.from ?? "/"} 上是${up ? ({ rw: "读写", r: "只读", "": "无权限" } as Record<string, string>)[up.v] : "无权限"}，删除这一条`, hint: "0", on: !own });
  return out;
}
async function pickCell(p: string, c: string, k: string) {
  morph.value = `${p}\u0000${c}`;
  window.setTimeout(() => (morph.value = ""), 400);
  await guard(() => sv.setCell(p, c, k === "inh" ? null : k === "no" ? "" : (k as "rw" | "r")), "没能改这一格");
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
  { value: "table" as const, label: "表格", disabled: sv.rawErrors.length > 0 },
  { value: "raw" as const, label: "原文" },
]);

const bakItems = computed<PopItem[]>(() => [
  { type: "head", label: "authz 的备份" },
  ...(sv.backupsAuthz.length ? sv.backupsAuthz.slice(0, 3) : []).map((b) => ({ key: b.id, label: b.time ? relativeDateTime(new Date(b.time * 1000).toISOString()) : b.id, sub: b.id, icon: History })),
  ...(sv.backupsAuthz.length ? [] : [{ label: "还没有备份", disabled: true } as PopItem]),
  { type: "sep" },
  { label: "备份都在 conf/.opensvn-backup/", sub: "每个文件保留最近 20 份", disabled: true },
]);
const pickBak = (id: string) => void sv.openReview({ id, time: sv.backupsAuthz.find((b) => b.id === id)?.time ?? null });
watch(() => sv.selPerson, () => void sv.loadEffective());
</script>

<template>
  <!-- 人员栏 -->
  <div class="paper ppl">
    <div class="ph">
      <Seg v-model="sv.peopleView" :options="VIEWS" />
      <span class="sp" />
      <Btn variant="out" size="sm" icon :title="sv.peopleView === 'users' ? '新建用户' : '新建组'" :aria-label="sv.peopleView === 'users' ? '新建用户' : '新建组'" @click="sv.dlg = { kind: sv.peopleView === 'users' ? 'userAdd' : 'groupAdd' }">
        <UserPlus v-if="sv.peopleView === 'users'" class="ic" /><Plus v-else class="ic" />
      </Btn>
    </div>
    <div class="pl-scroll">
      <template v-if="sv.peopleView === 'users'">
        <div v-for="x in u?.users ?? []" :key="x.name" :class="['pu', { cur: sv.selPerson === x.name }]">
          <div class="pu-r" role="button" tabindex="0" @click="sv.selectPerson(x.name)" @keydown.enter="sv.selectPerson(x.name)">
            <span class="av" :style="{ '--ah': avHue(x.name) }">{{ avTxt(x.name) }}</span>
            <span class="pu-t"><b>{{ x.name }}</b><span>{{ x.groups.length ? x.groups.map((g) => `@${g}`).join("、") : "不在任何组里" }}</span></span>
          </div>
          <div class="pu-x"><div><div class="pu-xi">
            <div class="pu-g">
              <span v-for="g in x.groups" :key="g" class="gchip">@{{ g }}<span class="x" role="button" :title="`移出 @${g}`" @click="leave(x.name, g)"><X /></span></span>
              <PopMenu v-if="joinItems(x.name).length" :items="joinItems(x.name)" :width="200" @pick="(g) => join(x.name, g)">
                <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />加入组</button></template>
              </PopMenu>
            </div>
            <div class="pu-acts">
              <Btn variant="out" size="xs" @click="sv.dlg = { kind: 'userReset', user: x.name }"><KeyRound class="ic" />重置密码</Btn>
              <Btn variant="out" size="xs" @click="sv.dlg = { kind: 'connect', user: x.name }"><Download class="ic" />连接客户端</Btn>
              <Btn variant="ghost" size="xs" class="red-t" @click="sv.dlg = { kind: 'userDel', user: x.name }"><Trash2 class="ic" />删除</Btn>
            </div>
          </div></div></div>
        </div>
        <div v-if="!u?.users.length" class="li"><span class="t"><span>还没有用户。点右上角的按钮新建第一个。</span></span></div>
      </template>
      <template v-else>
        <div v-for="g in u?.groups ?? []" :key="g.name" :class="['pu', { cur: sv.selPerson === `@${g.name}` }]">
          <div class="pu-r" role="button" tabindex="0" @click="sv.selectPerson(`@${g.name}`)" @keydown.enter="sv.selectPerson(`@${g.name}`)">
            <span class="av g"><Users /></span>
            <span class="pu-t"><b>@{{ g.name }}</b><span>{{ g.members.length }} 位成员</span></span>
          </div>
          <div class="pu-x"><div><div class="pu-xi">
            <div class="pu-g">
              <span v-for="m in g.members" :key="m" class="gchip">{{ m }}<span class="x" role="button" title="移出" @click="dropMember(g.name, m)"><X /></span></span>
              <PopMenu v-if="addMemberItems(g.name).length" :items="addMemberItems(g.name)" :width="200" @pick="(m) => guard(() => sv.setMembers(g.name, [...g.members, m]), '没能添加成员')">
                <template #default="{ toggle }"><button type="button" class="gchip add" @click="toggle"><Plus />添加成员</button></template>
              </PopMenu>
            </div>
            <div class="pu-acts"><Btn variant="ghost" size="xs" class="red-t" @click="delGroup(g.name)"><Trash2 class="ic" />删除组</Btn></div>
          </div></div></div>
        </div>
      </template>
    </div>
    <div v-if="sharedNote" class="note shared"><Info class="ic" /><span>{{ sharedNote }}</span></div>
    <div v-if="sv.peopleView === 'users' && u?.plain_text_passwords" class="plain">
      <div class="note"><Key class="ic" /><span><b>密码以明文保存</b>passwd 里的密码按原样存放，能读这个文件的人都看得到。</span></div>
    </div>
  </div>

  <!-- 权限栏 -->
  <div :class="['paper acl', { locked: sv.saving !== null }]" style="flex: 1; min-width: 0">
    <div class="ph">
      <h3>权限</h3>
      <Seg :model-value="sv.rawMode ? 'raw' : 'table'" :options="viewOpts" @update:model-value="(v) => sv.setRaw(v === 'raw')" />
      <span class="sp" />
      <Btn variant="out" size="sm" @click="sv.dlg = { kind: 'protect' }"><ShieldCheck class="ic sm" />保护分支…</Btn>
      <PopMenu :items="bakItems" align="right" :width="300" @open="sv.openBackups()" @pick="pickBak">
        <template #default="{ toggle }"><Btn variant="out" size="sm" icon title="备份与回滚" aria-label="备份与回滚" data-acl-baks @click="toggle"><History class="ic" /></Btn></template>
      </PopMenu>
    </div>

    <template v-if="sv.rawMode">
      <div v-if="firstErr" class="ed-err">
        <CircleAlert />
        <span><b>第 {{ firstErr.line }} 行有错</b><span class="mono">{{ firstErr.message }}</span><span style="display: block; margin-top: 3px; color: var(--ink-2)">改对之前不能保存，也不能切回表格。</span></span>
        <Btn v-if="guessFix" variant="out" size="xs" @click="applyFix">改成 @{{ guessFix.to }}</Btn>
      </div>
      <div v-else class="mx-leg top"><Info />直接编辑原文，保存前同样会预览差异、校验语法；切回表格时按原文重新解析。</div>
      <div class="ed-wrap">
        <div ref="gut" class="ed-gut" aria-hidden="true"><div v-for="(_, i) in lines" :key="i" :class="{ bad: errLines.has(i + 1) }">{{ i + 1 }}</div></div>
        <div ref="hlEl" class="ed-hl mono" aria-hidden="true"><div v-for="(toks, i) in hlLines" :key="i" class="ed-hl-l"><span v-for="(k, j) in toks" :key="j" :class="k.c ? `tk-${k.c}` : undefined">{{ k.t }}</span>{{ toks.length ? "" : " " }}</div></div>
        <textarea v-model="rawText" class="ed-ta" spellcheck="false" autocapitalize="off" aria-label="authz 原文" @scroll="onScroll" />
      </div>
    </template>

    <template v-else>
      <div v-if="selUser" class="me-strip">
        <User class="ic sm" /><span>右侧一列是 <b>{{ selUser }}</b> 的实际权限：{{ sv.groupsOf(selUser).map((g) => `@${g}`).join("、") || "不在任何组里" }}，同一路径的多条规则取最大，越具体的路径越优先。</span>
        <span class="sp" /><span class="cmd-hint hide-min">svnauthz accessof</span>
      </div>
      <div v-if="!sv.snapshot" class="sv-loading">正在读取权限…</div>
      <div v-else class="acl-scroll">
        <table class="mx">
          <thead>
            <tr>
              <th>路径</th>
              <th v-for="c in sv.columns" :key="c"><div class="who-h"><b>{{ c }}</b><span>{{ gcount(c) }}</span></div></th>
              <th v-if="selUser" class="me"><div class="who-h"><b>{{ selUser }}</b><span>实际权限</span></div></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in rows" :key="r.p" :class="{ fresh: sv.freshPaths.includes(r.p) }">
              <td><span class="path" :style="{ paddingLeft: `${r.depth * 16}px` }"><Database v-if="r.p === '/'" /><File v-else-if="/\.\w+$/.test(r.p)" /><Folder v-else />{{ r.p === "/" ? "/" : r.p.slice(r.p.lastIndexOf("/")) }}</span></td>
              <td v-for="c in sv.columns" :key="c">
                <PopMenu :items="cellItems(r.p, c)" :width="260" @pick="(k) => pickCell(r.p, c, k)">
                  <template #default="{ toggle, open }"><AclCell :cell="sv.cellOf(r.p, c)" :changed="sv.changedCell(r.p, c)" :open="open" :morph="morph === `${r.p}\u0000${c}`" @click="toggle" /></template>
                </PopMenu>
              </td>
              <td v-if="selUser" class="me"><AclCell :cell="effCell(r.p)" ro /></td>
            </tr>
          </tbody>
        </table>
        <div style="padding: 8px 10px"><Btn variant="link" size="xs" @click="sv.dlg = { kind: 'addPath' }"><Plus class="ic sm" />添加路径</Btn></div>
        <div class="mx-leg">
          <span class="l"><AclCell :cell="{ v: 'rw', inh: false, from: null }" ro /><AclCell :cell="{ v: 'r', inh: false, from: null }" ro /><AclCell :cell="{ v: '', inh: false, from: null }" ro />写明的规则</span>
          <span class="l"><AclCell :cell="{ v: 'r', inh: true, from: '/' }" ro />跟随上级目录</span>
          <span class="l"><i class="dot" style="background: var(--c-mod)" />改过，还没保存</span>
        </div>
      </div>
    </template>
  </div>
</template>
