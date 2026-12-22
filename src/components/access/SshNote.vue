<script setup lang="ts">
import { CircleAlert, CircleCheck, LoaderCircle, PlugZap, SquareTerminal } from "lucide-vue-next";
import { computed, onMounted, watch } from "vue";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import { parseSshUrl, sshShort } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import { t } from "../../i18n";

/** 检出对话框里，地址是 svn+ssh:// 时展开的说明条（handoff 4.1）：怎么连、测试连接、失败时先给一句结论。 */
const props = defineProps<{ url: string }>();
const access = useAccessStore();
const p = computed(() => parseSshUrl(props.url));
const on = computed(() => !!p.value);
const probe = access.sshProbe;
const win = computed(() => platformName.value === "windows");
const plink = computed(() => access.ssh?.program.kind === "tortoiseplink");
const agent = computed(() => (win.value ? "%USERPROFILE%\\.ssh" : "~/.ssh"));
const cmd = computed(() => (p.value ? `ssh -o BatchMode=yes ${p.value.user ? `${p.value.user}@` : ""}${p.value.host}${p.value.port ? ` -p ${p.value.port}` : ""} svnserve -t` : ""));

onMounted(() => void access.loadSsh());
watch(() => props.url.trim(), () => access.resetSshProbe());

function test() {
  void access.testSsh(props.url.trim());
}
function why() {
  if (probe.error) access.showSsh(probe.error, test);
}
</script>

<template>
  <div :class="['ah-sshw', { on }]">
    <div>
      <div v-if="probe.state === 'testing'" key="t" class="ah-ssh">
        <span class="pic"><LoaderCircle class="ic spin" /></span>
        <div><div class="t">{{ t("正在用 ssh 连接 {host}…", { host: p?.host ?? "" }) }}</div><div class="s mono">{{ cmd }}</div></div>
      </div>
      <div v-else-if="probe.state === 'ok' && probe.result" key="o" class="ah-ssh ok">
        <CircleCheck />
        <div><div class="t">{{ t("连上了，能访问 {path}", { path: p?.path || "/" }) }}</div><div class="s">{{ probe.result.key_used ? t("用的密钥：{key}", { key: probe.result.key_used }) : t("ssh 用本机的密钥登录了") }}</div></div>
        <Btn variant="ghost" size="sm" @click="test">{{ t("再测一次") }}</Btn>
      </div>
      <div v-else-if="probe.state === 'fail' && probe.error" key="f" class="ah-ssh bad">
        <CircleAlert />
        <div><div class="t">{{ t("连不上：{reason}", { reason: sshShort(probe.error) }) }}</div><div class="s">{{ t("svn 没有动本地目录。") }}</div></div>
        <Btn variant="out" size="sm" @click="why">{{ t("看原因和办法") }}</Btn>
      </div>
      <div v-else key="i" class="ah-ssh">
        <SquareTerminal />
        <div>
          <div class="t">{{ t("用这台电脑的 ssh 和密钥连接，不弹密码框") }}</div>
          <div v-if="plink" class="s">{{ t("用设置里选的 TortoisePlink，密钥从 Pageant 里读。") }}</div>
          <div v-else class="s">{{ t("以 {user} 登录（取自地址里的用户名，没有就是本机用户名），用 {agent} 里的密钥和 ssh-agent，和终端里的 ssh 一样。", { user: p?.user || t("本机用户名"), agent }) }}</div>
        </div>
        <Btn variant="out" size="sm" @click="test"><PlugZap class="ic sm" />{{ t("测试连接") }}</Btn>
      </div>
    </div>
  </div>
</template>
