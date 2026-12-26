<script setup lang="ts">
import { T } from "../../i18n/T";
import ErrLine from "./ErrLine.vue";
import { Check, CircleAlert, Database, Download, FolderOpen, Info, KeyRound, Lock, RefreshCw, TriangleAlert, UserPlus, UserRoundCheck, UserX, Users } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { usePeopleStore } from "../../stores/people";
import { usePodStore } from "../../stores/pod";
import { openDialog } from "../../api/bridge";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import { copyText } from "../../utils/clipboard";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import CopyBtn from "./CopyBtn.vue";
import { listText, t } from "../../i18n";

const sv = useServerStore();
const pod = usePodStore();
const router = useRouter();
const route = useRoute();
/** The dialog about a new account only offers an address inside a repository page. */
const inRepo = computed(() => route.name === "server-repo");
const kind = computed(() => sv.dlg?.kind);
const close = () => (sv.dlg = null);
const err = ref("");
const busy = ref(false);

/** 三段 12 位：Kp7-ruXe-29qL（去掉容易看错的 0 O 1 l I）。 */
function genPassword(): string {
  const A = "abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  const buf = new Uint32Array(12);
  crypto.getRandomValues(buf);
  const s = Array.from(buf, (n) => A[n % A.length]).join("");
  return `${s.slice(0, 4)}-${s.slice(4, 8)}-${s.slice(8)}`;
}
const pwMode = ref<"auto" | "manual">("auto");
const pw = ref(genPassword());
const pw1 = ref("");
const pw2 = ref("");
const rolling = ref(0);
const MODES = [
  { value: "auto" as const, get label() { return t("自动生成"); } },
  { value: "manual" as const, get label() { return t("手动输入"); } },
];
function regen() {
  pw.value = genPassword();
  rolling.value++;
}
const finalPw = computed(() => (pwMode.value === "auto" ? pw.value : pw1.value));
const pwErr = computed(() => (pwMode.value === "manual" && pw1.value && pw2.value && pw1.value !== pw2.value ? t("两次输入的不一样") : ""));
const pwOk = computed(() => (pwMode.value === "auto" ? true : pw1.value.length > 0 && pw1.value === pw2.value));

// ---- 新建用户 ----
const uname = ref("");
const picked = ref<string[]>([]);
const USER_RE = /^[A-Za-z0-9._@-]+$/;
const unameErr = computed(() => {
  const n = uname.value;
  if (!n) return "";
  if (!USER_RE.test(n)) return t("用户名只能用字母、数字、点、短横、下划线和 @");
  if (sv.users?.users.some((u) => u.name === n)) return t("已经有叫 {name} 的用户", { name: n });
  return "";
});
watch(kind, (k) => {
  err.value = "";
  busy.value = false;
  if (k === "userAdd" || k === "userReset") {
    pwMode.value = "auto";
    pw.value = genPassword();
    pw1.value = pw2.value = "";
  }
  if (k === "userAdd") {
    uname.value = "";
    picked.value = [];
  }
  if (k === "groupAdd") {
    gname.value = "";
    gpicked.value = [];
  }
  if (k === "connect") initConnect();
});
const toggle = (arr: string[], v: string) => (arr.includes(v) ? arr.splice(arr.indexOf(v), 1) : arr.push(v));
async function createUser() {
  if (!uname.value || unameErr.value || !pwOk.value) return;
  busy.value = true;
  err.value = "";
  try {
    const cred = await sv.addUser(uname.value, finalPw.value, [...picked.value]);
    sv.selPerson = cred.name;
    sv.dlg = { kind: "userCreated", cred, groups: [...picked.value] };
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 已创建 ----
const created = computed(() => (sv.dlg?.kind === "userCreated" ? sv.dlg : null));
const baseUrl = computed(() => sv.repoUrls?.lan[0] ?? sv.repoUrls?.local ?? "");
const shareRows = computed(() => {
  const c = created.value?.cred;
  if (!c) return [];
  return [...(inRepo.value ? [[t("地址"), `${baseUrl.value}/trunk`]] : []), [t("用户名"), c.name], [t("密码"), c.password]];
});
const copyAll = () => copyText(shareRows.value.map(([k, v]) => t("{label}：{value}", { label: k, value: v })).join("\n"));

// ---- 删除用户：他自己的权限规则也一起删 ----
const ownRules = computed(() =>
  (sv.snapshot?.parsed.sections ?? []).flatMap((s) => s.rules.filter((r) => r.principal === target.value).map((r) => ({ section: s.repo ? `${s.repo}:${s.path}` : s.path, access: r.access }))),
);

// ---- 重置密码 ----
const target = computed(() => (sv.dlg && "user" in sv.dlg ? sv.dlg.user : ""));
async function reset() {
  if (!pwOk.value) return;
  busy.value = true;
  try {
    await sv.resetPassword(target.value, finalPw.value);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 删除用户 ----
async function del() {
  busy.value = true;
  try {
    await sv.removeUser(target.value);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 停用 / 恢复 ----
const people = usePeopleStore();
/** `use-sasl` repositories do not read passwd: disabling changes nothing there. */
const saslRepos = computed(() => (people.access?.name === target.value ? people.access.repos.filter((r) => r.sasl) : []));
const repoNote = (name: string) => people.notesOf(sv.nodeId).repos[name] ?? "";
async function setDisabled(disabled: boolean) {
  busy.value = true;
  err.value = "";
  try {
    await people.setDisabled(target.value, disabled);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 新建组 ----
const gname = ref("");
const gpicked = ref<string[]>([]);
const gErr = computed(() => {
  const n = gname.value;
  if (!n) return "";
  if (!/^[A-Za-z0-9._-]+$/.test(n)) return t("组名只能用字母、数字、点、短横和下划线");
  if (sv.users?.groups.some((g) => g.name === n)) return t("已经有叫 {name} 的组", { name: n });
  return "";
});
async function addGroup() {
  if (!gname.value || gErr.value) return;
  busy.value = true;
  try {
    const name = gname.value;
    const n = gpicked.value.length;
    const done = await sv.addGroup(name, [...gpicked.value]);
    close();
    // 账号与权限页不列组：不提示的话，建完看不出变化。
    if (done && !inRepo.value) pod.result({ id: "srv-group-add", wcPath: null, title: () => t("已新建组 @{name}", { name }), sub: n ? () => t("{n} 位成员", { n }) : () => t("还没有成员") });
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 以此账号连接客户端 ----
const curl = ref("");
const dest = ref("");
const cuser = ref("");
const cpass = ref("");
const fresh = ref(false);
const homeOf = () => (sv.node?.root ?? "").replace(/[\\/][^\\/]+[\\/]?$/, "");
function initConnect() {
  const d = sv.dlg;
  if (d?.kind !== "connect") return;
  cuser.value = d.user;
  cpass.value = d.password ?? "";
  fresh.value = !!d.password;
  curl.value = `${baseUrl.value}/trunk`;
  const s = platformName.value === "windows" ? "\\" : "/";
  dest.value = `${homeOf()}${s}work${s}${sv.curRepo}-${d.user.split(/[.-]/)[0]}`;
}
async function pickDest() {
  const p = await openDialog({ directory: true, title: t("选择检出目录") });
  if (typeof p === "string") dest.value = `${p.replace(/[\\/]+$/, "")}${platformName.value === "windows" ? "\\" : "/"}${sv.curRepo}-${cuser.value.split(/[.-]/)[0]}`;
}
const connectOk = computed(() => /^(svn|svn\+ssh|https?|file):\/\/\S+$/i.test(curl.value.trim()) && dest.value.trim() !== "" && cuser.value.trim() !== "" && cpass.value !== "");
const keychain = computed(() => (platformName.value === "windows" ? t("Windows 凭据管理器") : t("钥匙串")));
async function connect() {
  if (!connectOk.value) return;
  await sv.connectClient({ url: curl.value.trim(), dest: dest.value.trim(), user: cuser.value.trim(), password: cpass.value }, router);
}
</script>

<template>
  <!-- 新建用户 -->
  <Dialog :open="kind === 'userAdd'" :title="t('新建用户')" :width="484" :icon="UserPlus" @close="close">
    <p class="dlg-desc">{{ t("写入账号文件 passwd，选中的组写入 authz。保存前都会先备份。") }}</p>
    <div class="sv-form">
      <div class="field">
        <label class="label" for="ua-name">{{ t("用户名") }}</label>
        <input id="ua-name" v-model="uname" :class="['input mono', { err: !!unameErr }]" type="text" spellcheck="false" autocapitalize="off" placeholder="he.qing" data-autofocus />
        <span v-if="unameErr" class="sv-fe"><CircleAlert />{{ unameErr }}</span>
        <span v-else class="sv-fh">{{ t("登录 svn 时用的名字，区分大小写") }}</span>
      </div>
      <div class="field">
        <span class="label">{{ t("密码") }}</span>
        <Seg v-model="pwMode" :options="MODES" />
        <template v-if="pwMode === 'manual'">
          <div class="two"><input v-model="pw1" class="input" type="password" :placeholder="t('输入密码')" autocomplete="new-password" /><input v-model="pw2" :class="['input', { err: !!pwErr }]" type="password" :placeholder="t('再输入一次')" autocomplete="new-password" /></div>
          <span v-if="pwErr" class="sv-fe"><CircleAlert />{{ pwErr }}</span>
          <span v-else class="sv-fh">{{ t("至少 8 位。passwd 不限制，这是 OpenSvn 的建议") }}</span>
        </template>
        <template v-else>
          <div class="pw"><span :key="rolling" :class="['mono', { roll: rolling > 0 }]">{{ pw }}</span><Btn variant="ghost" size="xs" icon :title="t('换一个')" :aria-label="t('换一个')" @click="regen"><RefreshCw class="ic" /></Btn><CopyBtn :text="pw" :title="t('复制密码')" /></div>
          <span class="sv-fh">{{ t("随机字母和数字，用短横分成三段方便抄写。创建后会显示这一次，方便你发给他") }}</span>
        </template>
      </div>
      <div v-if="sv.users?.groups.length" class="field">
        <span class="label">{{ t("加入组") }}</span>
        <div class="ck-row"><button v-for="g in sv.users.groups" :key="g.name" type="button" :class="['ckl', { on: picked.includes(g.name) }]" @click="toggle(picked, g.name)"><span :class="['cb', { on: picked.includes(g.name) }]"><Check class="ic" /></span><span class="mono">@{{ g.name }}</span></button></div>
      </div>
    </div>
    <div class="note"><Lock class="ic" /><span>{{ t("passwd 是明文文件，密码会按原样写进去，能读这个文件的人都看得到。") }}</span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="busy" :disabled="!uname || !!unameErr || !pwOk" @click="createUser">{{ busy ? t("正在创建…") : t("创建用户") }}</Btn></template>
  </Dialog>

  <!-- 已创建 -->
  <Dialog :open="kind === 'userCreated'" :title="t('已创建 {name}', { name: created?.cred.name ?? '' })" :width="484" :backdrop-close="false" split @close="close">
    <template #icon><UserRoundCheck /></template>
    <p class="dlg-desc">{{ t("把下面的账号发给他。关掉这个窗口后，OpenSvn 不会再显示这个密码，忘了只能重置。") }}</p>
    <div class="share">
      <div v-for="[k, v] in shareRows" :key="k" class="kv" style="display: grid"><span class="muted">{{ k }}</span><span class="mono ell">{{ v }}</span><CopyBtn :text="v" :title="t('复制{label}', { label: k })" /></div>
    </div>
    <div class="note"><Info class="ic" /><span>{{ created?.groups.length ? t("已备份 passwd 和 authz，{name} 加入了 {groups}。", { name: created.cred.name, groups: listText(created.groups.map((g) => `@${g}`)) }) : t("已备份 passwd 和 authz。") }}</span></div>
    <template #footer>
      <Btn v-if="inRepo" variant="out" @click="created && (sv.dlg = { kind: 'connect', user: created.cred.name, password: created.cred.password })"><Download class="ic sm" />{{ t("以此账号连接客户端") }}</Btn>
      <Btn variant="out" @click="copyAll"><span style="display: contents">{{ t("复制全部") }}</span></Btn>
      <Btn variant="primary" @click="close">{{ t("完成") }}</Btn>
    </template>
  </Dialog>

  <!-- 重置密码 -->
  <Dialog :open="kind === 'userReset'" :title="t('重置 {name} 的密码', { name: target })" :width="440" :icon="KeyRound" @close="close">
    <p class="dlg-desc">{{ t("旧密码立即失效。他电脑上 svn 记住的旧密码，下次连接时会要求重新登录。") }}</p>
    <div class="sv-form">
      <div class="field">
        <span class="label">{{ t("新密码") }}</span>
        <Seg v-model="pwMode" :options="MODES" />
        <div v-if="pwMode === 'manual'" class="two"><input v-model="pw1" class="input" type="password" :placeholder="t('输入密码')" /><input v-model="pw2" :class="['input', { err: !!pwErr }]" type="password" :placeholder="t('再输入一次')" /></div>
        <div v-else class="pw"><span :key="rolling" :class="['mono', { roll: rolling > 0 }]">{{ pw }}</span><Btn variant="ghost" size="xs" icon :title="t('换一个')" :aria-label="t('换一个')" @click="regen"><RefreshCw class="ic" /></Btn><CopyBtn :text="pw" :title="t('复制密码')" /></div>
      </div>
    </div>
    <div class="note"><Info class="ic" /><span>{{ t("重置前会备份 passwd。重置后新密码会复制到剪贴板。") }}</span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="busy" :disabled="!pwOk" @click="reset">{{ t("重置密码") }}</Btn></template>
  </Dialog>

  <!-- 删除用户 -->
  <Dialog :open="kind === 'userDel'" :title="t('删除用户 {name}？', { name: target })" :width="440" :icon="UserX" danger @close="close">
    <p class="dlg-desc">{{ t("他将不能再登录这个仓库。历史提交里的作者名不受影响。") }}</p>
    <div class="sv-sec">{{ t("会改动") }}</div>
    <div class="flist">
      <div class="fr"><span class="mono" style="width: 56px">passwd</span><span><T k="删除 {name} 这一行"><template #name><span class="mono">{{ target }}</span></template></T></span></div>
      <div v-for="g in sv.groupsOf(target)" :key="g" class="fr"><span class="mono" style="width: 56px">authz</span><span><T k="从 {group} 移出"><template #group><span class="mono">@{{ g }}</span></template></T></span></div>
      <div v-for="r in ownRules" :key="r.section" class="fr"><span class="mono" style="width: 56px">authz</span><span><T k="删除 {section} 里的 {rule}"><template #section><span class="mono">[{{ r.section }}]</span></template><template #rule><span class="mono">{{ target }} = {{ r.access }}</span></template></T></span></div>
    </div>
    <div class="note"><Info class="ic" /><span>{{ t("删除前会备份 passwd 和 authz，删错了可以从「备份与回滚」里恢复。") }}</span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="red" :loading="busy" @click="del">{{ t("删除用户") }}</Btn></template>
  </Dialog>

  <!-- 停用账号 -->
  <Dialog :open="kind === 'userDisable'" :title="t('停用账号 {name}？', { name: target })" :width="484" :icon="UserX" danger @close="close">
    <p class="dlg-desc">{{ t("停用后该账号无法再通过 conf/passwd 登录此节点的仓库。密码、所属组与 authz 权限规则全部保留，随时可以恢复。") }}</p>
    <div v-if="saslRepos.length" class="note warn">
      <TriangleAlert class="ic" />
      <div class="note-body">
        <b>{{ t("以下 {n} 个仓库使用 SASL 登录，停用对它们无效", { n: saslRepos.length }) }}</b>
        <span>{{ t("这些仓库不通过 conf/passwd 验证密码，如需禁止访问请在 SASL 凭据库中单独处理：") }}</span>
        <div class="sasl-list">
          <div v-for="r in saslRepos" :key="r.repo" class="sasl-row">
            <Database class="ic" /><span class="mono ell" :title="r.repo">{{ r.repo }}</span><span class="sasl-note" :title="repoNote(r.repo)">{{ repoNote(r.repo) }}</span><span class="tag sm neu">{{ t("SASL 登录") }}</span>
          </div>
        </div>
      </div>
    </div>
    <div class="note"><Info class="ic" /><span><T k="操作前会自动备份服务器上的 {file}。历史提交中的作者名不受影响。"><template #file><span class="mono">conf/passwd</span></template></T></span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="red" :loading="busy" @click="setDisabled(true)">{{ t("确认停用") }}</Btn></template>
  </Dialog>

  <!-- 恢复账号 -->
  <Dialog :open="kind === 'userEnable'" :title="t('恢复账号 {name}？', { name: target })" :width="440" :icon="UserRoundCheck" @close="close">
    <p class="dlg-desc">{{ t("恢复后该账号将使用原有密码立即恢复登录，保留的所属组与权限规则随即重新生效。") }}</p>
    <div class="note"><Info class="ic" /><span><T k="操作前会自动备份服务器上的 {file}。"><template #file><span class="mono">conf/passwd</span></template></T></span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="busy" @click="setDisabled(false)">{{ t("确认恢复") }}</Btn></template>
  </Dialog>

  <!-- 新建组 -->
  <Dialog :open="kind === 'groupAdd'" :title="t('新建组')" :width="484" :icon="Users" @close="close">
    <p class="dlg-desc">{{ t("组写在 authz 的 [groups] 里，给组设权限比逐个给人设更好维护。") }}</p>
    <div class="sv-form">
      <div class="field">
        <label class="label" for="ga-name">{{ t("组名") }}</label>
        <input id="ga-name" v-model="gname" :class="['input mono', { err: !!gErr }]" type="text" spellcheck="false" placeholder="qa" data-autofocus @keydown.enter.prevent="addGroup" />
        <span v-if="gErr" class="sv-fe"><CircleAlert />{{ gErr }}</span>
        <span v-else class="sv-fh">{{ t("规则里写作 @{name}", { name: gname || t("组名") }) }}</span>
      </div>
      <div v-if="sv.users?.users.length" class="field">
        <span class="label">{{ t("成员") }}</span>
        <div class="ck-row"><button v-for="x in sv.users.users" :key="x.name" type="button" :class="['ckl', { on: gpicked.includes(x.name) }]" @click="toggle(gpicked, x.name)"><span :class="['cb', { on: gpicked.includes(x.name) }]"><Check class="ic" /></span><span class="mono">{{ x.name }}</span></button></div>
      </div>
    </div>
    <div class="note"><Info class="ic" /><span>{{ inRepo ? t("新组还没有任何权限。建好后在右边的表格里给它设。") : t("新组还没有任何权限。建好后到仓库的「用户与权限」里给它设。") }}</span></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="busy" :disabled="!gname || !!gErr" @click="addGroup">{{ t("新建组") }}</Btn></template>
  </Dialog>

  <!-- 以此账号连接客户端 -->
  <Dialog :open="kind === 'connect'" :title="t('以 {name} 连接客户端', { name: cuser })" :width="520" :icon="Download" @close="close">
    <p class="dlg-desc">{{ t("在这台电脑上用这个仓库账号检出 {repo}，检出后出现在「工作副本」里。", { repo: sv.curRepo ?? "" }) }}</p>
    <div class="sv-form">
      <div class="field"><label class="label" for="cn-url">{{ t("仓库地址") }}</label><input id="cn-url" v-model="curl" class="input mono" type="text" spellcheck="false" /></div>
      <div class="field"><label class="label" for="cn-dest">{{ t("本地目录") }}</label><div class="input-row"><input id="cn-dest" v-model="dest" class="input mono" type="text" spellcheck="false" /><Btn variant="out" size="sm" @click="pickDest"><FolderOpen class="ic sm" />{{ t("选择") }}</Btn></div></div>
      <div class="two">
        <div class="field"><label class="label" for="cn-user">{{ t("用户名") }}</label><input id="cn-user" v-model="cuser" class="input mono" type="text" spellcheck="false" /></div>
        <div class="field"><label class="label" for="cn-pass">{{ t("密码") }}</label><input id="cn-pass" v-model="cpass" class="input" type="password" :placeholder="t('输入 {name} 的密码', { name: cuser })" autocomplete="off" data-autofocus @keydown.enter.prevent="connect" /></div>
      </div>
      <span class="sv-fh">{{ fresh ? t("刚创建的密码已经填好。") : t("忘了密码可以先重置。") }}{{ t("密码只交给 svn checkout 一次，由 svn 记在{place}里，OpenSvn 不另存。", { place: keychain }) }}</span>
    </div>
    <div class="note info"><Info class="ic" /><span>{{ t("仓库账号和服务端的管理身份（{who}）互不相干，检出后提交、更新都用 {name}。", { who: sv.isRemote ? t("SSH 账号 {user}", { user: sv.node?.user ?? "" }) : t("这台电脑的系统用户"), name: cuser }) }}</span></div>
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :disabled="!connectOk" @click="connect"><Download class="ic sm inv" />{{ t("检出") }}</Btn></template>
  </Dialog>
</template>
