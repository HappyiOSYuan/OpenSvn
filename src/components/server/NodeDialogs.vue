<script setup lang="ts">
import { T } from "../../i18n/T";
import { Check, CircleAlert, FolderOpen, Info, LoaderCircle, Pencil, PlugZap, Server, ServerOff, ShieldCheck, Trash2, TriangleAlert, FingerprintPattern, KeyRound } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { openDialog } from "../../api/bridge";
import type { SshNodeDraft, SshProbeStep } from "../../api/types";
import { platformName } from "../../platform";
import { useRepoStore } from "../../stores/repo";
import { useServerStore } from "../../stores/server";
import { parseHost } from "../../utils/hostInput";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import Seg from "../ui/Seg.vue";
import ErrLine from "./ErrLine.vue";
import FixBlock from "./FixBlock.vue";
import { listText, readText, t } from "../../i18n";

const sv = useServerStore();
const router = useRouter();
const kind = computed(() => sv.dlg?.kind);
const close = () => (sv.dlg = null);
const keychain = computed(() => (platformName.value === "windows" ? t(" Windows 凭据管理器") : t("系统钥匙串")));

// ---------------------------------------------------------------- 添加 / 连接设置
const name = ref("");
const host = ref("");
const port = ref("");
const user = ref("");
const auth = ref<"key" | "password">("key");
const keyPath = ref("");
const secret = ref("");
const root = ref("");
const editId = computed(() => (sv.dlg?.kind === "nodeForm" ? (sv.dlg.edit ?? null) : null));
const AUTH = [
  { value: "key", get label() { return t("私钥文件"); } },
  { value: "password", get label() { return t("密码"); } },
] as const;

watch(
  () => sv.dlg?.kind === "nodeForm",
  (open) => {
    if (!open) return;
    const seed = sv.formSeed && (sv.formSeed.edit ?? null) === editId.value ? sv.formSeed.draft : null;
    const n = editId.value ? sv.nodes.find((x) => x.id === editId.value) : null;
    name.value = seed?.name ?? n?.name ?? "";
    host.value = seed?.host ?? n?.host ?? "";
    const stored = seed?.sshPort ?? n?.ssh_port ?? 22;
    port.value = stored === 22 ? "" : String(stored);
    user.value = seed?.user ?? n?.user ?? "";
    auth.value = seed?.auth ?? n?.auth ?? "key";
    keyPath.value = seed?.keyPath ?? n?.key_path ?? "";
    secret.value = seed?.secret ?? "";
    root.value = seed?.root ?? (n && n.root !== "" ? n.root : "");
    sv.formSeed = null;
  },
  { immediate: true },
);
const portOk = computed(() => !port.value.trim() || (/^\d+$/.test(port.value.trim()) && Number(port.value) > 0 && Number(port.value) < 65536));
const parsed = computed(() => parseHost(host.value));
/** `ssh://user@host:port` and friends are taken apart into their boxes once the field is left. */
function splitHost() {
  const p = parsed.value;
  if (p.problem) return;
  host.value = p.host;
  if (p.user) user.value = p.user;
  if (p.port) port.value = p.port === "22" ? "" : p.port;
}
function toRepo() {
  const url = parsed.value.checkoutUrl;
  if (!url) return;
  close();
  void router.push("/repo").then(() => (useRepoStore().dlg = { kind: "bm-add", url }));
}
const formOk = computed(() => !!name.value.trim() && !!parsed.value.host && !parsed.value.problem && !!user.value.trim() && portOk.value && (auth.value === "password" || !!keyPath.value.trim()) && (!!editId.value || auth.value === "key" || !!secret.value));
function draft(): SshNodeDraft {
  splitHost();
  const d: SshNodeDraft = { name: name.value.trim(), host: host.value.trim(), sshPort: Number(port.value.trim() || 22), user: user.value.trim(), auth: auth.value, root: root.value.trim() };
  if (auth.value === "key") d.keyPath = keyPath.value.trim();
  if (secret.value) d.secret = secret.value;
  return d;
}
async function pickKey() {
  const p = await openDialog({ title: t("选择私钥文件") });
  if (typeof p === "string") keyPath.value = p;
}
async function submit() {
  if (!formOk.value) return;
  const d = draft();
  secret.value = "";
  if (editId.value) {
    await sv.editNode(editId.value, d);
  } else {
    const id = await sv.addNode(d);
    if (id) await router.push(`/server/${encodeURIComponent(id)}`);
  }
}

// 认证方式切换：整块重排，高度 240ms ease-out，新内容淡入
const authBox = ref<HTMLElement | null>(null);
const authIn = ref<HTMLElement | null>(null);
let h0 = 0;
watch(
  auth,
  async () => {
    const box = authBox.value;
    const inner = authIn.value;
    if (!box || !inner || document.documentElement.classList.contains("rm")) return;
    await nextTick();
    const h1 = inner.offsetHeight;
    if (!h0 || h0 === h1) return;
    box.style.transition = "none";
    box.style.height = `${h0}px`;
    void box.offsetHeight;
    box.style.transition = "height 240ms var(--e-out)";
    box.style.height = `${h1}px`;
    window.setTimeout(() => {
      box.style.transition = "";
      box.style.height = "";
    }, 260);
  },
  { flush: "post" },
);
function onAuth(v: string) {
  h0 = authIn.value?.offsetHeight ?? 0;
  auth.value = v as "key" | "password";
}

// ---------------------------------------------------------------- 正在连接 / 连接失败
const scan = computed(() => sv.scan);
const draftNow = computed(() => scan.value.draft);
const failing = computed<SshProbeStep | null>(() => scan.value.steps.find((s) => !s.ok) ?? null);
const failed = computed(() => !scan.value.busy && (!!failing.value || !!scan.value.error));
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const ROWS = computed(() => {
  const d = draftNow.value;
  const idDetail = d ? t("{user}，{how}", { user: d.user, how: d.auth === "password" ? t("密码") : t("私钥 {file}", { file: baseName(d.keyPath ?? "") }) }) : "";
  return [
    { label: t("连接 {host}:{port}", { host: d?.host ?? "", port: d?.sshPort ?? 22 }), detail: "" },
    { label: t("验证身份"), detail: idDetail },
    { label: t("查找 svnadmin、svnlook、svnserve"), detail: "" },
    { label: t("读取仓库根目录"), detail: scan.value.root },
  ];
});
type RowState = "done" | "bad" | "run" | "wait";
function rowState(i: number): RowState {
  const s = scan.value;
  if (i < s.revealed) return s.steps[i]?.ok ? "done" : "bad";
  if (i === s.revealed && s.busy) return "run";
  return "wait";
}
const RS_TEXT: Record<RowState, string> = {
  get done() { return t("完成"); },
  get bad() { return t("失败"); },
  get run() { return t("进行中"); },
  get wait() { return ""; },
};
const info = computed(() => {
  const f = failing.value;
  const d = draftNow.value;
  if (scan.value.error) return { title: editId.value ? t("没能保存连接设置") : t("没能添加节点"), lead: scan.value.error, raw: "" };
  if (!f || !d) return { title: "", lead: "", raw: "" };
  const msg = f.message ?? "";
  if (f.key === "connect") return { title: t("连不上 {name}", { name: d.host }), lead: t("检查地址和端口，或者确认这台电脑能访问服务器所在的网络（可能要先连 VPN）。"), raw: msg };
  if (f.key === "auth")
    return {
      title: t("SSH 认证失败"),
      lead: d.auth === "password" ? t("服务器拒绝了 {user} 的密码。检查密码，或者改用私钥登录。", { user: d.user }) : t("服务器拒绝了 {user} 的私钥。确认私钥口令正确，这把私钥对应的公钥已经加到服务器的 ~/.ssh/authorized_keys 里，或者改用密码登录。", { user: d.user }),
      raw: msg,
    };
  if (f.key === "tools")
    return f.fix_command || f.output
      ? { title: f.missing?.length ? t("这台服务器上没有 {list}", { list: listText(f.missing) }) : msg, lead: t("SSH 登录成功，但找不到 Subversion 的服务端工具。在服务器上装好 Subversion 后再连接。"), raw: f.output ?? "" }
      : { title: t("不能管理这台服务器"), lead: msg, raw: "" };
  return { title: t("找不到仓库根目录"), lead: msg || t("没有找到仓库根目录，请手动填写服务器上存放仓库的目录。"), raw: "" };
});
const scanTitle = computed(() => (failed.value ? info.value.title : editId.value ? t("正在检查{name}", { name: draftNow.value?.name ?? "" }) : t("正在连接{name}", { name: draftNow.value?.name ?? "" })));
const scanDesc = computed(() => (failed.value ? info.value.lead : t("会检查服务器上的 svn 工具和仓库目录。")));
const fixOfStep = computed(() => {
  const f = failing.value;
  return f && f.fix_command ? ({ kind: "tool_missing", code: null, message: "", fix_command: f.fix_command, fix_note: f.fix_note ?? null } as const) : null;
});
const fixOfError = computed(() => (scan.value.error ? sv.fixErr : null));
function cancelScan() {
  sv.cancelScan();
}

// ---------------------------------------------------------------- 主机指纹
const fpd = computed(() => (sv.dlg?.kind === "fingerprint" ? sv.dlg : null));
const changed = computed(() => !!fpd.value?.old);
const fpText = (f: { sha256: string }) => `SHA256:${f.sha256}`;
const fpBusy = ref(false);
const keyFile = computed(() => `/etc/ssh/ssh_host_${(fpd.value?.fp.algo ?? "ED25519").toLowerCase()}_key.pub`);
async function trust() {
  fpBusy.value = true;
  try {
    const flowAdd = !!fpd.value?.flow && !sv.scan.edit;
    const id = await sv.trustHostKey();
    if (id && flowAdd) await router.push(`/server/${encodeURIComponent(id)}`);
  } catch (e) {
    sv.dlg = null;
    sv.failPod("srv-fp", () => t("没能记下主机指纹"), e);
  } finally {
    fpBusy.value = false;
  }
}

// ---------------------------------------------------------------- 重命名 / 移除
const newName = ref("");
watch(
  () => kind.value === "nodeRename",
  (o) => o && (newName.value = sv.node?.name ?? ""),
);
const err = ref("");
const busy = ref(false);
watch(kind, () => {
  err.value = "";
  busy.value = false;
});
async function rename() {
  const v = newName.value.trim();
  if (!v) return;
  busy.value = true;
  try {
    await sv.renameNode(v);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}
async function remove() {
  busy.value = true;
  try {
    await sv.removeNode();
    close();
    await router.push("/server/local");
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---------------------------------------------------------------- 带命令的错误
const re = computed(() => (sv.dlg?.kind === "remoteErr" ? sv.dlg : null));
</script>

<template>
  <!-- 添加远程节点 / 连接设置 -->
  <Dialog :open="kind === 'nodeForm'" :title="editId ? t('连接设置') : t('添加远程节点')" :width="484" :icon="Server" @close="close">
    <p class="dlg-desc">{{ editId ? t("改过的地址、账号和认证方式保存后会重新检查一次连接。") : t("通过 SSH 管理一台 Linux 服务器上的 svn 仓库。管理身份就是这个 SSH 账号，和仓库里的用户无关。") }}</p>
    <form class="sv-form" @submit.prevent="submit">
      <div class="field"><label class="label" for="nf-name">{{ t("名称") }}</label><input id="nf-name" v-model="name" class="input" type="text" spellcheck="false" :placeholder="t('运营内网')" data-autofocus /></div>
      <div class="three">
        <div class="field"><label class="label" for="nf-host">{{ t("主机") }}</label><input id="nf-host" v-model="host" :class="['input mono', { err: !!parsed.problem }]" type="text" spellcheck="false" autocapitalize="off" placeholder="10.20.8.14" @change="splitHost" /></div>
        <div class="field"><label class="label" for="nf-port">{{ t("SSH 端口") }}</label><input id="nf-port" v-model="port" :class="['input mono', { err: !portOk }]" type="text" inputmode="numeric" placeholder="22" /></div>
        <div class="field"><label class="label" for="nf-user">{{ t("用户") }}</label><input id="nf-user" v-model="user" class="input mono" type="text" spellcheck="false" autocapitalize="off" placeholder="ops" /></div>
      </div>
      <div v-if="parsed.problem" class="nf-bad" role="alert">
        <span class="sv-fe"><CircleAlert />{{ parsed.problem }}</span>
        <div v-if="parsed.checkoutUrl" class="note"><Info class="ic" /><span>{{ t("只是拉取和提交代码的话，请到「工作副本」里添加仓库。") }}<button type="button" class="sv-lnk" @click="toRepo">{{ t("去添加仓库") }}</button></span></div>
      </div>
      <span v-else-if="!portOk" class="sv-fe" role="alert"><CircleAlert />{{ t("端口要是 1 到 65535 的数字，留空按 22") }}</span>
      <div class="field"><span class="label">{{ t("认证方式") }}</span><Seg :model-value="auth" :options="[...AUTH]" @update:model-value="(v) => onAuth(String(v))" /></div>
      <div ref="authBox" class="nf-auth">
        <div ref="authIn" :key="auth" class="nf-auth-in">
          <div v-if="auth === 'key'" class="two">
            <div class="field">
              <label class="label" for="nf-key">{{ t("私钥") }}</label>
              <div class="input-row"><input id="nf-key" v-model="keyPath" class="input mono" type="text" spellcheck="false" placeholder="~/.ssh/id_ed25519" /><Btn variant="out" size="sm" @click="pickKey"><FolderOpen class="ic sm" />{{ t("选择") }}</Btn></div>
            </div>
            <div class="field"><label class="label" for="nf-secret">{{ t("私钥口令") }}</label><input id="nf-secret" v-model="secret" class="input" type="password" autocomplete="off" :placeholder="editId ? t('留空表示不改') : t('没有口令就留空')" /></div>
          </div>
          <div v-else class="field"><label class="label" for="nf-pw">{{ t("密码") }}</label><input id="nf-pw" v-model="secret" class="input" type="password" autocomplete="off" :placeholder="editId ? t('留空表示不改') : ''" /></div>
        </div>
      </div>
      <div class="field">
        <label class="label" for="nf-root">{{ t("仓库根目录") }}</label>
        <input id="nf-root" v-model="root" class="input mono" type="text" spellcheck="false" :placeholder="t('自动查找')" />
        <span class="sv-fh">{{ t("留空时在 svnserve 的 -r、systemd 单元和 /srv/svn、/var/svn、/home/svn 里找") }}</span>
      </div>
      <button type="submit" hidden />
    </form>
    <div class="note"><KeyRound class="ic" /><span>{{ auth === "password" ? t("密码存在{place}里，私钥文件本身不复制。", { place: keychain }) : t("私钥口令存在{place}里，私钥文件本身不复制。", { place: keychain }) }}</span></div>
    <template #footer>
      <Btn variant="out" @click="close">{{ t("取消") }}</Btn>
      <Btn variant="primary" :disabled="!formOk" @click="submit"><PlugZap class="ic sm inv" />{{ editId ? t("保存并连接") : t("连接") }}</Btn>
    </template>
  </Dialog>

  <!-- 正在连接 / 连接失败 -->
  <Dialog :open="kind === 'nodeScan'" :title="scanTitle" :width="484" :danger="failed" @close="cancelScan">
    <template #icon><ServerOff v-if="failed" /><PlugZap v-else /></template>
    <p class="dlg-desc">{{ scanDesc }}</p>
    <div v-if="!scan.error" class="nd-scan" role="list">
      <div v-for="(r, i) in ROWS" :key="i" :class="['nd-sc', rowState(i)]" role="listitem">
        <span class="nd-sc-i"><Check v-if="rowState(i) === 'done'" /><CircleAlert v-else-if="rowState(i) === 'bad'" /><LoaderCircle v-else-if="rowState(i) === 'run'" class="spin" /></span>
        <span class="ell" style="flex: 1">{{ r.label }}<span v-if="r.detail && rowState(i) === 'done'" class="muted mono nd-sc-d">{{ r.detail }}</span></span>
        <span class="muted">{{ RS_TEXT[rowState(i)] }}</span>
      </div>
    </div>
    <details v-if="failed && info.raw" class="nd-raw" open>
      <summary>{{ t("原始输出") }}</summary>
      <pre class="sv-raw">{{ info.raw }}</pre>
    </details>
    <FixBlock v-if="fixOfStep" :err="fixOfStep" />
    <FixBlock v-else-if="fixOfError" :err="fixOfError" />
    <template #footer>
      <template v-if="failed"><Btn variant="out" @click="sv.backToForm()">{{ t("返回修改") }}</Btn><Btn variant="primary" @click="sv.retryScan()"><PlugZap class="ic sm inv" />{{ t("重试") }}</Btn></template>
      <Btn v-else variant="out" @click="cancelScan">{{ t("取消") }}</Btn>
    </template>
  </Dialog>

  <!-- 主机指纹：模态，不能点遮罩关闭 -->
  <Dialog :open="kind === 'fingerprint'" :title="changed ? t('{host} 的主机指纹变了', { host: fpd?.host ?? '' }) : t('第一次连接 {host}', { host: fpd?.host ?? '' })" :width="484" :closable="false" :backdrop-close="false" :danger="changed" @close="void 0">
    <template #icon><TriangleAlert v-if="changed" /><FingerprintPattern v-else /></template>
    <p class="dlg-desc">{{ changed ? t("和之前记下的不一样。可能是服务器重装过，也可能有人在冒充它。向服务器管理员确认之前，不要继续连接。") : t("还不能确认这台主机的身份。向服务器管理员核对下面的指纹，一致再继续。") }}</p>
    <template v-if="fpd">
      <div :class="['fpbox', { red: changed }]">
        <div class="alg">{{ changed ? t("{algo} 密钥指纹，现在", { algo: fpd.fp.algo }) : t("{algo} 密钥指纹", { algo: fpd.fp.algo }) }}</div>
        <div class="fp">{{ fpText(fpd.fp) }}</div>
        <template v-if="changed && fpd.old">
          <div class="alg" style="margin-top: 8px">{{ t("之前记下的") }}</div>
          <div class="fp old">{{ fpText(fpd.old) }}</div>
        </template>
      </div>
      <div v-if="!changed" class="sv-fh" style="margin: -4px 0 8px"><T k="服务器管理员可以在服务器上运行 {cmd} 看到同样的指纹。"><template #cmd><span class="mono">ssh-keygen -lf {{ keyFile }}</span></template></T></div>
      <div v-if="!changed" class="note"><ShieldCheck class="ic" /><span>{{ t("信任后记在 OpenSvn 自己的已知主机列表里，以后指纹变了会提醒你。") }}</span></div>
    </template>
    <template #footer>
      <template v-if="changed">
        <Btn variant="ghost" style="margin-right: auto; color: var(--c-conf)" :loading="fpBusy" @click="trust">{{ t("我已核对，更新指纹") }}</Btn>
        <Btn variant="primary" data-autofocus @click="sv.refuseHostKey()">{{ t("断开") }}</Btn>
      </template>
      <template v-else>
        <Btn variant="out" @click="sv.refuseHostKey()">{{ t("取消") }}</Btn>
        <Btn variant="primary" :loading="fpBusy" data-autofocus @click="trust"><ShieldCheck v-if="!fpBusy" class="ic sm inv" />{{ t("信任并连接") }}</Btn>
      </template>
    </template>
  </Dialog>

  <!-- 重命名节点 -->
  <Dialog :open="kind === 'nodeRename'" :title="t('重命名节点')" :width="440" :icon="Pencil" @close="close">
    <div class="field"><label class="label" for="nr-n">{{ t("名称") }}</label><input id="nr-n" v-model="newName" class="input" type="text" spellcheck="false" data-autofocus @keydown.enter.prevent="rename" /></div>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="primary" :loading="busy" :disabled="!newName.trim()" @click="rename">{{ t("保存") }}</Btn></template>
  </Dialog>

  <!-- 从 OpenSvn 里移除 -->
  <Dialog :open="kind === 'nodeRemove'" :title="t('移除{name}？', { name: sv.node?.name ?? '' })" :width="440" :icon="Trash2" danger @close="close">
    <p class="dlg-desc">{{ t("只移除 OpenSvn 里的这条记录和钥匙串里的口令，服务器上的仓库、用户和备份都不受影响。以后可以再添加回来。") }}</p>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">{{ t("取消") }}</Btn><Btn variant="red" :loading="busy" @click="remove">{{ t("移除") }}</Btn></template>
  </Dialog>

  <!-- 带命令的错误 -->
  <Dialog :open="kind === 'remoteErr'" :title="readText(re?.title ?? '')" :width="484" :icon="CircleAlert" danger @close="close">
    <p v-if="re" class="dlg-desc">{{ re.err.message }}</p>
    <FixBlock v-if="re" :err="re.err" />
    <template #footer><Btn variant="out" @click="close">{{ t("关闭") }}</Btn></template>
  </Dialog>
</template>
