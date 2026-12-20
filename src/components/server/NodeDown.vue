<script setup lang="ts">
import { RefreshCw, ServerOff, Settings2 } from "lucide-vue-next";
import { computed } from "vue";
import { useServerStore } from "../../stores/server";
import Btn from "../ui/Btn.vue";
import FixBlock from "./FixBlock.vue";

/** 远程节点连不上：工作区居中的单列说明（沿用「环境检查」版式）。仓库和备份都在服务器上，连上之前不显示。 */
const sv = useServerStore();
const err = computed(() => sv.connError);
const name = computed(() => sv.node?.name ?? "");
const host = computed(() => sv.node?.host ?? "");
const connecting = computed(() => sv.nodeConn === "connecting");

const title = computed(() => {
  switch (err.value?.kind) {
    case "ssh_auth_failed":
      return "SSH 认证失败";
    case "tool_missing":
      return "这台服务器上缺少 Subversion 的服务端工具";
    case "remote_permission":
      return `${sv.node?.user} 没有权限管理这些仓库`;
    case "ssh_host_changed":
      return `${host.value} 的主机指纹变了`;
    case "ssh_host_unknown":
      return `还没有信任 ${host.value}`;
    default:
      return `连不上${name.value}`;
  }
});
const lead = computed(() => {
  switch (err.value?.kind) {
    case "ssh_auth_failed":
      return `服务器拒绝了 ${sv.node?.user} 的${sv.node?.auth === "password" ? "密码" : "私钥或口令"}。到「连接设置」里检查，或者确认公钥已经加到服务器的 ~/.ssh/authorized_keys 里。`;
    case "ssh_host_changed":
    case "ssh_host_unknown":
      return "没有核对并信任这台主机的指纹之前，OpenSvn 不会登录。";
    case "tool_missing":
    case "remote_permission":
      return "SSH 登录成功，但服务器上的环境还不能管理仓库。";
    default:
      return "服务器可能在重启，或者这台电脑不在它所在的网络里（可能要先连 VPN）。仓库和备份都在服务器上，连上之前这里不显示。";
  }
});
const raw = computed(() => err.value?.message ?? "");
</script>

<template>
  <div class="sv-scroll">
    <div class="setup node-down">
      <div class="su-ic red"><ServerOff /></div>
      <h1>{{ title }}</h1>
      <p>{{ lead }}</p>
      <div v-if="raw" class="nd-raw">
        <details open>
          <summary>原始输出</summary>
          <pre class="sv-raw">{{ raw }}</pre>
        </details>
      </div>
      <FixBlock v-if="err" :err="err" />
      <div class="su-acts" style="justify-content: flex-start">
        <Btn variant="primary" size="big" :loading="connecting" @click="sv.reconnect()"><RefreshCw v-if="!connecting" class="ic inv" />重新连接</Btn>
        <Btn variant="out" size="big" @click="sv.dlg = { kind: 'nodeForm', edit: sv.nodeId }"><Settings2 class="ic" />连接设置…</Btn>
      </div>
    </div>
  </div>
</template>
