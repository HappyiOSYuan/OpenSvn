<script setup lang="ts">
import { CircleAlert, CircleCheck, CircleFadingArrowUp, Info, LoaderCircle, RefreshCw } from "lucide-vue-next";
import { computed } from "vue";
import appIcon from "../../assets/app-icon.png";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import { useUpdaterStore } from "../../stores/updater";
import { t } from "../../i18n";
import { fmtLastCheck } from "../../utils/updateFmt";
import "../../styles/updater.css";

/** 设置里的「应用更新」分组：当前版本、检查更新、自动检查、有新版本时、退出时自动安装。 */
const up = useUpdaterStore();

const onOff = computed<{ value: "on" | "off"; label: string }[]>(() => [
  { value: "on", label: t("开", { ctx: "switch" }) },
  { value: "off", label: t("关", { ctx: "switch" }) },
]);
const dlOptions = computed<{ value: "auto" | "notify"; label: string }[]>(() => [
  { value: "auto", label: t("自动下载") },
  { value: "notify", label: t("只提醒") },
]);
const autoCheck = computed<"on" | "off">(() => (up.prefs.update_auto_check ? "on" : "off"));
const autoDl = computed<"auto" | "notify">(() => (up.prefs.update_auto_download ? "auto" : "notify"));
const onQuit = computed<"on" | "off">(() => (up.prefs.update_install_on_quit ? "on" : "off"));

const popup = computed<"on" | "off">(() => (up.prefs.update_popup_prompt ? "on" : "off"));

const lastText = computed(() => (up.manualChecking ? t("正在连接 GitHub…") : up.lastCheckedAt ? t("上次检查：{when}", { when: fmtLastCheck(up.lastCheckedAt) }) : t("还没有检查过")));

/** 版本行下面的一行结果；检查中不出。 */
const result = computed<{ kind: "latest" | "found" | "failed" | "skipped"; text: string; link?: string } | null>(() => {
  if (up.manualChecking) return null;
  const s = up.state;
  const v = up.version;
  if ((s.kind === "available" || s.kind === "downloading" || s.kind === "ready") && !up.skipped) {
    if (s.kind === "ready") return { kind: "found", text: t("新版本 {version} 已下载好", { version: v }), link: t("更新说明") };
    return up.prefs.update_auto_download ? { kind: "found", text: t("发现新版本 {version}，正在后台下载", { version: v }), link: t("更新说明") } : { kind: "found", text: t("发现新版本 {version}", { version: v }), link: t("查看并下载") };
  }
  if (s.kind === "error" && (s.phase === "check" || up.manualResult === "failed")) return { kind: "failed", text: t("检查失败：连不上 GitHub，请检查网络或代理") };
  if (up.manualResult === "latest" && s.kind === "up-to-date" && !up.prefs.update_skipped_version) return { kind: "latest", text: t("已是最新版本") };
  if (up.prefs.update_skipped_version) return { kind: "skipped", text: t("已跳过 {version}，有更新的版本时再提醒", { version: up.prefs.update_skipped_version }), link: t("撤销跳过") };
  if (s.kind === "up-to-date" && up.manualResult === "latest") return { kind: "latest", text: t("已是最新版本") };
  return null;
});

async function unskip() {
  await up.setPrefs({ update_skipped_version: "" });
  await up.check();
}
function link() {
  const r = result.value;
  if (r?.kind === "skipped") void unskip();
  else up.openPanel();
}
</script>

<template>
  <section id="st-au" class="st-sec au-set">
    <h2 class="st-h">{{ t("应用更新") }}</h2>
    <div class="st-card">
      <div class="st-row">
        <div class="st-about">
          <img class="st-logo app-icon-img" :src="appIcon" alt="" />
          <div>
            <div class="st-l">OpenSvn <span class="mono">{{ up.current }}</span></div>
            <div class="st-sub">{{ lastText }}</div>
          </div>
        </div>
        <Btn v-if="up.manualChecking" variant="out" size="sm" disabled><LoaderCircle class="ic sm spin" />{{ t("正在检查…") }}</Btn>
        <Btn v-else variant="out" size="sm" :disabled="!up.enabled" :title="up.enabled ? undefined : t('开发版本不检查更新')" @click="up.checkNow()"><RefreshCw class="ic sm" />{{ t("检查更新") }}</Btn>
      </div>
      <Transition name="st-sub">
        <div v-if="result" :key="result.kind" :class="['st-subrow', result.kind === 'latest' ? 'ok' : result.kind === 'failed' ? 'err' : 'info']">
          <div class="st-subrow-in">
            <div class="st-sub">
              <CircleCheck v-if="result.kind === 'latest'" />
              <CircleFadingArrowUp v-else-if="result.kind === 'found'" />
              <CircleAlert v-else-if="result.kind === 'failed'" />
              <Info v-else />{{ result.text }}
            </div>
            <Btn v-if="result.link" variant="link" size="sm" @click="link">{{ result.link }}</Btn>
          </div>
        </div>
      </Transition>
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("自动检查更新") }}</div>
          <div class="st-sub">{{ t("启动时检查一次，之后每 6 小时检查一次 GitHub 上的新版本") }}</div>
        </div>
        <Seg :model-value="autoCheck" :options="onOff" @update:model-value="up.setPrefs({ update_auto_check: $event === 'on' })" />
      </div>
      <Transition name="st-sub">
        <div v-if="autoCheck === 'off'" class="st-subrow">
          <div class="st-subrow-in"><div class="st-sub"><Info />{{ t("关掉以后，可以随时在上面点「检查更新」") }}</div></div>
        </div>
      </Transition>
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("发现新版本时弹出提醒") }}</div>
          <div class="st-sub">{{ t("每个新版本只主动弹出一次；正在提交、更新或输入文字时会等做完再弹") }}</div>
        </div>
        <Seg :model-value="popup" :options="onOff" :aria-label="t('发现新版本时弹出提醒')" @update:model-value="up.setPrefs({ update_popup_prompt: $event === 'on' })" />
      </div>
      <Transition name="st-sub">
        <div v-if="popup === 'off'" class="st-subrow">
          <div class="st-subrow-in"><div class="st-sub"><Info />{{ t("关掉以后，有新版本时只在侧栏底部显示小标签，不会主动弹出提醒窗口。") }}</div></div>
        </div>
      </Transition>
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("有新版本时") }}</div>
          <div class="st-sub">{{ autoDl === "auto" ? t("在后台下载，下载好后提醒你重启") : t("只在侧栏底部提醒，由你决定什么时候下载") }}</div>
        </div>
        <Seg :model-value="autoDl" :options="dlOptions" @update:model-value="up.setPrefs({ update_auto_download: $event === 'auto' })" />
      </div>
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("退出时自动安装") }}</div>
          <div class="st-sub">{{ t("已下载好但还没重启时，退出 OpenSvn 会顺带装好新版本") }}</div>
        </div>
        <Seg :model-value="onQuit" :options="onOff" @update:model-value="up.setPrefs({ update_install_on_quit: $event === 'on' })" />
      </div>
    </div>
  </section>
</template>
