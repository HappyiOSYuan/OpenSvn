<script setup lang="ts">
import { T } from "../../i18n/T";
import { ChevronDown, ChevronRight, CircleAlert, Fingerprint, KeyRound, ShieldAlert, ShieldCheck, SquareTerminal } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import { fpText } from "../../utils/access";
import { copyText } from "../../utils/clipboard";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import CopyCmd from "./CopyCmd.vue";
import { t } from "../../i18n";

/** svn+ssh 连不上时的原因对话框（handoff 4.2）：一句结论、原因、能做的事、折叠的原始输出。不替用户做安全决定：指纹变了没有一键信任。 */
const access = useAccessStore();
const d = access.sshDlg;
const e = computed(() => d.error);
const win = computed(() => platformName.value === "windows");
const raw = ref(false);
watch(() => d.open, (o) => o && (raw.value = false));

const host = computed(() => e.value?.ssh_host ?? "");
const user = computed(() => e.value?.ssh_user ?? "");
const login = computed(() => (user.value ? `${user.value}@${host.value}` : host.value));
const portArg = computed(() => (e.value?.ssh_port ? ` -p ${e.value.ssh_port}` : ""));
const key = computed(() => e.value?.key_files?.[0] ?? (win.value ? "%USERPROFILE%\\.ssh\\id_ed25519" : "~/.ssh/id_ed25519"));
const pub = computed(() => `${key.value}.pub`);
const kind = computed(() => e.value?.kind ?? "other");

const title = computed(() => {
  switch (kind.value) {
    case "ssh_host_unknown":
      return t("还没有信任这台主机");
    case "ssh_host_changed":
      return t("主机指纹和上次不一样");
    case "ssh_no_key":
      return t("这台电脑上还没有 ssh 密钥");
    case "ssh_auth_failed":
      return t("服务器没有接受你的密钥");
    case "ssh_key_locked":
      return t("密钥有口令，ssh 在后台用不了");
    default:
      return t("连不上服务器");
  }
});
const danger = computed(() => ["ssh_host_changed", "ssh_auth_failed", "ssh_unreachable"].includes(kind.value));
const icon = computed(() => (kind.value === "ssh_host_unknown" ? ShieldCheck : kind.value === "ssh_host_changed" ? ShieldAlert : kind.value === "ssh_no_key" || kind.value === "ssh_key_locked" ? KeyRound : kind.value === "ssh_auth_failed" ? KeyRound : CircleAlert));

const adminNote = computed(
  () => {
    const p = { host: host.value, user: user.value ?? "", pub: pub.value, cmd: win.value ? "type" : "cat" };
    return user.value
      ? t("请把我的 ssh 公钥加到服务器 {host} 上用户 {user} 的授权里，让我可以用 svn+ssh 访问仓库。公钥在我的电脑上：{pub}（用 {cmd} 命令可以看到内容）。", p)
      : t("请把我的 ssh 公钥加到服务器 {host} 上的授权里，让我可以用 svn+ssh 访问仓库。公钥在我的电脑上：{pub}（用 {cmd} 命令可以看到内容）。", p);
  },
);
const rawText = computed(() => [e.value?.ssh_command ? `$ ${e.value.ssh_command}` : "", e.value?.ssh_output ?? "", e.value?.message ?? ""].filter(Boolean).join("\n"));
const copied = ref(false);
async function copyNote() {
  await copyText(adminNote.value);
  copied.value = true;
  window.setTimeout(() => (copied.value = false), 1600);
}
</script>

<template>
  <Dialog :open="d.open" :title="title" :width="520" :icon="icon" :danger="danger" @close="access.closeSsh()">
    <div v-if="e" class="rb-dlg ah-sshx">
      <!-- 还没有信任这台主机 -->
      <template v-if="kind === 'ssh_host_unknown'">
        <p class="dlg-desc">{{ t("第一次连这台主机，ssh 要先记下它的指纹。指纹和管理员给你的一致，才能信任它。") }}</p>
        <div class="kv-box">
          <div class="kv"><span class="muted">{{ t("主机") }}</span><span class="mono">{{ host }}{{ e.ssh_port ? `:${e.ssh_port}` : "" }}</span></div>
          <div v-if="e.fingerprint" class="kv"><span class="muted">{{ t("指纹") }}</span><span class="mono fp">{{ fpText(e.fingerprint) }}</span></div>
        </div>
        <p class="ah-or"><T k="也可以在终端里连一次，看到以 {mark} 开头的输出就说明连上了，按 Ctrl+C 退出："><template #mark><span class="mono">( success</span></template></T></p>
        <CopyCmd :text="`ssh${portArg} -T ${login}`" />
        <div class="note info"><Fingerprint class="ic" /><span><T k="点「指纹一致，信任这台主机」会把上面的指纹写入 {file}，和在终端里回答 yes 一样。"><template #file><span class="mono">{{ win ? "%USERPROFILE%\\.ssh\\known_hosts" : "~/.ssh/known_hosts" }}</span></template></T></span></div>
        <div v-if="d.trustError" class="note red" role="alert"><CircleAlert class="ic" /><span>{{ d.trustError }}</span></div>
      </template>

      <!-- 指纹变了 -->
      <template v-else-if="kind === 'ssh_host_changed'">
        <p class="dlg-desc"><b>{{ t("先别连。") }}</b>{{ t("这台主机现在给出的指纹和上次记下的不一样：可能是服务器重装了，也可能有人在中间冒充它。向管理员问清楚再往下。") }}</p>
        <div class="kv-box">
          <div class="kv"><span class="muted">{{ t("主机") }}</span><span class="mono">{{ host }}{{ e.ssh_port ? `:${e.ssh_port}` : "" }}</span></div>
          <div v-if="e.old_fingerprint" class="kv"><span class="muted">{{ t("上次记的") }}</span><span class="mono fp">{{ fpText(e.old_fingerprint) }}</span></div>
          <div v-if="e.fingerprint" class="kv"><span class="muted">{{ t("这次收到") }}</span><span class="mono fp ah-diff">{{ fpText(e.fingerprint) }}</span></div>
        </div>
        <p class="ah-or">{{ t("管理员确认服务器换过密钥后，删掉旧记录，再重试：") }}</p>
        <CopyCmd :text="`ssh-keygen -R ${host}`" />
      </template>

      <!-- 没有密钥 -->
      <template v-else-if="kind === 'ssh_no_key'">
        <p class="dlg-desc"><T k="svn+ssh 靠密钥登录，不弹密码框。这台电脑的 {dir} 里没有私钥，ssh-agent 里也没有。"><template #dir><span class="mono">{{ win ? "%USERPROFILE%\\.ssh" : "~/.ssh" }}</span></template></T></p>
        <div class="ah-steps">
          <div class="ah-step"><span class="n">1</span><div><div class="t">{{ t("生成一把密钥") }}</div><CopyCmd :text="`ssh-keygen -t ed25519 -C &quot;${login || 'me'}&quot;`" /></div></div>
          <div class="ah-step"><span class="n">2</span><div><div class="t">{{ t("把公钥发给管理员") }}</div><CopyCmd :text="win ? 'type %USERPROFILE%\\.ssh\\id_ed25519.pub' : 'cat ~/.ssh/id_ed25519.pub'" /></div></div>
          <div class="ah-step"><span class="n">3</span><div><div class="t">{{ t("管理员加好以后，回来重试") }}</div></div></div>
        </div>
      </template>

      <!-- 密钥被拒 -->
      <template v-else-if="kind === 'ssh_auth_failed'">
        <p class="dlg-desc">{{ t("服务器见到了你的密钥，但没有接受。通常是管理员还没把这把公钥加进去，或者地址里的用户名不对。") }}</p>
        <div class="kv-box">
          <div class="kv"><span class="muted">{{ t("用户名") }}</span><span class="mono">{{ user || t("（本机用户名）") }}</span></div>
          <div class="kv"><span class="muted">{{ t("试过的密钥") }}</span><span class="mono">{{ e.key_files?.length ? e.key_files.join("\n") : t("ssh 默认的密钥") }}</span></div>
        </div>
        <div class="raw-l">{{ t("给管理员的说明") }}</div>
        <pre class="raw adm selectable">{{ adminNote }}</pre>
      </template>

      <!-- 密钥有口令 -->
      <template v-else-if="kind === 'ssh_key_locked'">
        <p class="dlg-desc">{{ t("这把密钥设了口令，要 ssh-agent 替你记住它。OpenSvn 在后台连接，没法弹出口令输入框。") }}</p>
        <div v-if="!win" class="ah-steps">
          <div class="ah-step"><span class="n">1</span><div><div class="t">{{ t("把密钥交给 ssh-agent，口令存进钥匙串") }}</div><CopyCmd :text="`ssh-add --apple-use-keychain ${key}`" /></div></div>
          <div class="ah-step"><span class="n">2</span><div><div class="t">{{ t("回来重试") }}</div></div></div>
        </div>
        <div v-else class="ah-steps">
          <div class="ah-step"><span class="n">1</span><div><div class="t">{{ t("用管理员身份运行 PowerShell，让 ssh-agent 服务自动运行") }}</div><CopyCmd :text="'Get-Service ssh-agent | Set-Service -StartupType Automatic; Start-Service ssh-agent'" /><div class="fh">{{ t("需要管理员权限，OpenSvn 不会替你运行。") }}</div></div></div>
          <div class="ah-step"><span class="n">2</span><div><div class="t">{{ t("把密钥交给 ssh-agent，再回来重试") }}</div><CopyCmd :text="`ssh-add ${key}`" /></div></div>
        </div>
      </template>

      <!-- 其他 -->
      <template v-else>
        <p class="dlg-desc">{{ t("没能连上 {host}。检查网络、地址和端口，再试一次。", { host: host || t("这台服务器") }) }}</p>
        <pre class="raw selectable">{{ e.message }}</pre>
      </template>

      <div v-if="rawText && kind !== 'other'" class="ah-rawwrap">
        <button type="button" class="link-btn ah-rawb" @click="raw = !raw"><component :is="raw ? ChevronDown : ChevronRight" class="ic sm" /><SquareTerminal class="ic sm" />{{ t("ssh 和 svn 的原始输出") }}</button>
        <pre v-if="raw" class="raw selectable">{{ rawText }}</pre>
      </div>
    </div>
    <template #footer>
      <Btn variant="out" @click="access.closeSsh()">{{ kind === "ssh_host_unknown" ? t("取消") : t("关闭") }}</Btn>
      <template v-if="kind === 'ssh_host_unknown'">
        <Btn variant="out" @click="access.retrySsh()">{{ t("我在终端里确认过了，重试") }}</Btn>
        <Btn variant="primary" :loading="d.busy" :disabled="!e?.fingerprint" @click="access.trustSsh()"><ShieldCheck class="ic sm inv" />{{ t("指纹一致，信任这台主机") }}</Btn>
      </template>
      <template v-else-if="kind === 'ssh_host_changed'"><Btn variant="primary" @click="access.retrySsh()">{{ t("已删掉旧记录，重试") }}</Btn></template>
      <template v-else-if="kind === 'ssh_auth_failed'">
        <Btn variant="out" @click="copyNote">{{ copied ? t("已复制") : t("复制给管理员的说明") }}</Btn>
        <Btn variant="primary" @click="access.retrySsh()">{{ t("重试") }}</Btn>
      </template>
      <Btn v-else variant="primary" @click="access.retrySsh()">{{ t("重试") }}</Btn>
    </template>
  </Dialog>
</template>
