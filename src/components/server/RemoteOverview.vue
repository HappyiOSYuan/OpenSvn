<script setup lang="ts">
import { sentences } from "./sentences";
import { T } from "../../i18n/T";
import { Database, FingerprintPattern, Folder, KeyRound } from "lucide-vue-next";
import { computed } from "vue";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import Btn from "../ui/Btn.vue";
import CopyBtn from "./CopyBtn.vue";
import NodeLower from "./NodeLower.vue";
import { t } from "../../i18n";

/** 远程节点概览：svnserve 只读状态（不启停）、SSH 身份、主机指纹。 */
const sv = useServerStore();
const node = computed(() => sv.node);
const st = computed(() => sv.status);
const running = computed(() => st.value?.state === "running");
const systemd = computed(() => st.value?.manager === "systemd");
const uptime = computed(() => {
  const s = st.value?.uptime_secs;
  if (s == null) return "";
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  return d ? t("{n} 天", { n: d }) : h ? t("{h} 小时 {m} 分", { h, m }) : t("{n} 分钟", { n: Math.max(m, 1) });
});
const heroTitle = computed(() => (running.value ? t("svnserve 正在运行") : t("svnserve 没有运行")));
const heroSub = computed(() => {
  if (systemd.value) {
    const base = t("由服务器的 svnserve.service 管理，OpenSvn 只读取状态，不启停它。");
    return running.value ? sentences(base, uptime.value ? t("已运行 {time}。", { time: uptime.value }) : "") : sentences(base, st.value?.message ?? "");
  }
  return st.value?.message ?? t("没有检测到 svnserve 进程");
});
const base = computed(() => st.value?.local_url ?? `svn://${node.value?.host}`);
const version = computed(() => sv.toolPath("svnserve")?.version ?? sv.toolPath("svnadmin")?.version ?? "");
const secretPlace = computed(() => (platformName.value === "windows" ? t(" Windows 凭据管理器") : t("系统钥匙串")));
const identity = computed(() =>
  node.value?.auth === "password" ? t("密码登录，密码存在{place}里", { place: secretPlace.value }) : t("私钥 {key}，口令存在{place}里", { key: node.value?.key_path ?? "", place: secretPlace.value }),
);
const fp = computed(() => st.value?.fingerprint ?? null);
</script>

<template>
  <div class="sv-scroll">
    <div class="sv-in">
      <div class="svc">
        <div class="svc-top">
          <div class="svc-main">
            <div :key="sv.swapKey" :class="['svc-st', { swap: sv.swapKey > 0 }]">
              <i :class="['live big', running ? '' : 'off']" />
              <h2>{{ heroTitle }}</h2>
              <span v-if="st?.manager" class="tag neu">{{ systemd ? "systemd" : t("进程") }}</span>
            </div>
            <p class="svc-sub">{{ heroSub }}</p>
            <div class="svc-facts">
              <span v-if="version" class="fact-c"><T k="版本 {v}"><template #v><b>{{ version }}</b></template></T></span>
              <span class="fact-c"><T k="端口 {port}"><template #port><b>{{ st?.port ?? node?.port }}</b></template></T></span>
              <span class="fact-c"><Folder /><b class="ell" style="max-width: 280px">{{ st?.root ?? node?.root }}</b></span>
              <span class="fact-c hide-min"><Database /><T k="{count} 个仓库"><template #count><b>{{ sv.repos.length }}</b></template></T></span>
            </div>
          </div>
          <div class="addr">
            <div :class="['addr-r', { dim: !running }]"><span class="k">{{ t("地址") }}</span><span class="v">{{ base }}<i>/&lt;{{ t("仓库") }}&gt;</i></span><CopyBtn :text="`${base}/`" :title="t('复制地址')" /></div>
            <div class="addr-r"><span class="k">SSH</span><span class="v">{{ st?.ssh ?? `${node?.user}@${node?.host}:${node?.ssh_port ?? 22}` }}</span><CopyBtn :text="st?.ssh ?? ''" :title="t('复制')" /></div>
          </div>
        </div>
        <div class="svc-perm">
          <div class="perm"><span class="perm-ic"><KeyRound /></span><span class="perm-t"><b>{{ t("SSH 身份") }}</b><span :title="identity">{{ identity }}</span></span><Btn variant="out" size="sm" @click="sv.dlg = { kind: 'nodeForm', edit: sv.nodeId }">{{ t("连接设置…") }}</Btn></div>
          <div class="perm"><span class="perm-ic"><FingerprintPattern /></span><span class="perm-t"><b>{{ t("主机指纹") }}</b><span v-if="fp" class="mono" style="font-size: 11.5px" :title="`SHA256:${fp.sha256}`">{{ fp.algo }} SHA256:{{ fp.sha256.slice(0, 16) }}…</span><span v-else>{{ t("还没有记下这台主机的指纹") }}</span></span></div>
        </div>
      </div>
      <NodeLower />
    </div>
  </div>
</template>
