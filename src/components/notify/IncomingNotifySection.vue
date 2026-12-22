<script setup lang="ts">
import { Check, ExternalLink, Info } from "lucide-vue-next";
import { computed } from "vue";
import { useIncomingStore } from "../../stores/incoming";
import { useWorkspaceStore } from "../../stores/workspace";
import { t } from "../../i18n";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import "../../styles/notify.css";

/** 设置里的「新提交通知」分组。系统到底让不让发通知读不到，所以给一个测试按钮，不写「已开启 / 已拒绝」。 */
const nc = useIncomingStore();
const ws = useWorkspaceStore();
const onOff = computed<{ value: "on" | "off"; label: string }[]>(() => [
  { value: "on", label: t("开", { ctx: "switch" }) },
  { value: "off", label: t("关", { ctx: "switch" }) },
]);
const enabled = computed<"on" | "off">(() => (nc.prefs.enabled ? "on" : "off"));
const overlap = computed<"on" | "off">(() => (nc.prefs.only_overlap ? "on" : "off"));
const where = computed(() => (nc.platform === "win" ? t("到系统设置的「系统 - 通知」里允许 OpenSvn") : t("到系统设置的「通知」里允许 OpenSvn")));
</script>

<template>
  <section id="st-notify" class="st-sec">
    <h2 class="st-h">{{ t("新提交通知") }}<span class="set-hs">{{ t("别人提交新版本时提醒你，自己提交的不打扰") }}</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("开启新提交通知") }}</div>
          <div class="st-sub">{{ nc.prefs.enabled ? t("每 5 分钟检查一次；窗口在后台发系统通知（同一仓库合并为一条），在前台在右上角显示轻提示") : t("定时检查服务器，发现别人提交了新版本时提醒你；默认关闭") }}</div>
        </div>
        <Seg :model-value="enabled" :options="onOff" :aria-label="t('开启新提交通知')" @update:model-value="nc.setPrefs({ enabled: $event === 'on' })" />
      </div>
      <template v-if="nc.prefs.enabled">
        <div class="st-row">
          <div>
            <div class="st-l">{{ t("系统通知") }}</div>
            <div v-if="!nc.supported" class="st-sub nt-err">{{ t("这台电脑的系统不支持通知，只能在窗口里看到轻提示") }}</div>
            <div v-else-if="nc.lastError" class="st-sub nt-err">{{ t("系统通知没发出去：{error}", { error: nc.lastError }) }}</div>
            <div class="st-sub">{{ t("发一条测试通知试试。没看到的话，{where}", { where }) }}</div>
          </div>
          <div class="st-row-end">
            <Btn variant="link" size="sm" @click="nc.openSettings()"><ExternalLink class="ic sm" />{{ t("打开系统设置") }}</Btn>
            <Btn variant="out" size="sm" :disabled="!nc.supported" @click="nc.test()">{{ t("发送测试通知") }}</Btn>
          </div>
        </div>
        <div class="st-row">
          <div>
            <div class="st-l">{{ t("只提醒改到了我也改过的文件") }}</div>
            <div class="st-sub">{{ t("仅当别人的新提交涉及你本地未提交的改动文件时才提醒") }}</div>
          </div>
          <Seg :model-value="overlap" :options="onOff" :aria-label="t('只提醒改到了我也改过的文件')" @update:model-value="nc.setPrefs({ only_overlap: $event === 'on' })" />
        </div>
        <div class="nt-pick">
          <div class="nt-head">
            <div>
              <div class="st-l">{{ t("提醒哪些工作副本") }}<span class="nt-h">{{ t("已开启 {n} / {total} 个", { n: nc.enabledCount, total: ws.list.length }) }}</span></div>
              <div class="st-sub">{{ t("只检查勾选的工作副本；也可以在左侧栏右键工作副本直接开关") }}</div>
            </div>
            <div class="nt-acts">
              <Btn variant="link" size="sm" @click="nc.setPrefs({ off: [] })">{{ t("全选") }}</Btn>
              <Btn variant="link" size="sm" @click="nc.setPrefs({ off: ws.list.map((w) => w.path) })">{{ t("全不选") }}</Btn>
            </div>
          </div>
          <div class="nt-list">
            <button v-for="w in ws.list" :key="w.path" type="button" class="nt-row" role="checkbox" :aria-checked="nc.watches(w.path)" @click="nc.setWatched(w.path, !nc.watches(w.path))">
              <span :class="['cb', { on: nc.watches(w.path) }]"><Check v-if="nc.watches(w.path)" class="ic inv xs" /></span>
              <span class="nt-info"><span class="nt-name" :title="w.name">{{ w.name }}</span><span class="nt-br">{{ w.branch }}</span></span>
              <span :class="['nt-st', { on: nc.watches(w.path) }]">{{ nc.watches(w.path) ? t("已开启") : t("已关闭") }}</span>
            </button>
          </div>
        </div>
      </template>
      <div v-else class="st-subrow">
        <div class="st-subrow-in"><div class="st-sub"><Info />{{ t("开启后，第一次发通知时系统可能会询问是否允许。") }}</div></div>
      </div>
    </div>
  </section>
</template>
