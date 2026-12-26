<script setup lang="ts">
import { ScrollText, Trash2 } from "lucide-vue-next";
import { onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { cmdlogClear, cmdlogStats } from "../../api/svn";
import type { CmdLogStats } from "../../api/types";
import { useCmdlogStore } from "../../stores/cmdlog";
import { usePodStore } from "../../stores/pod";
import { useSettingsStore } from "../../stores/settings";
import Btn from "../ui/Btn.vue";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import { t } from "../../i18n";
import Seg from "../ui/Seg.vue";
import "../../styles/extras.css";

/** 设置里的「命令记录」：保留多久、用了多少、清空，和打开记录的入口。 */
const settings = useSettingsStore();
const router = useRouter();
const log = useCmdlogStore();
const pod = usePodStore();
const stats = ref<CmdLogStats | null>(null);
const confirm = ref(false);
const busy = ref(false);

async function loadStats() {
  try {
    stats.value = await cmdlogStats();
  } catch {
    stats.value = null;
  }
}
onMounted(() => void loadStats());
const size = (b: number) => (b >= 1024 * 1024 ? `${(b / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`);
async function clearAll() {
  busy.value = true;
  try {
    const n = await cmdlogClear();
    confirm.value = false;
    await loadStats();
    pod.result({ wcPath: null, tone: "ok", title: () => t("已清空 {n} 条命令记录", { n }), ttl: 3000 });
  } finally {
    busy.value = false;
  }
}
function open() {
  log.openFor();
  void router.push("/log");
}
</script>

<template>
  <section id="st-log" class="st-sec">
    <h2 class="st-h">{{ t("命令记录") }}<span class="set-hs">{{ t("OpenSvn 运行过的 svn 命令，只存在这台电脑上") }}</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("保留多久") }}</div>
          <div class="st-sub">{{ t("写了备注的记录不会被清理；密码在写进记录前就打了码") }}</div>
        </div>
        <Seg :model-value="String(settings.cmdlogDays)" :options="['7', '30', '90'].map((value) => ({ value, label: t('{n} 天', { n: value }) }))" :aria-label="t('保留多久')" @update:model-value="settings.setCmdlogDays(Number($event) as 7 | 30 | 90)" />
      </div>
      <div class="st-row">
        <div>
          <div class="st-l">{{ t("现在存了") }}</div>
          <div class="st-sub">{{ stats ? t("{n} 条，{size}", { n: stats.count, size: size(stats.size_bytes) }) : "—" }}</div>
        </div>
        <Btn variant="out" size="sm" @click="open"><ScrollText class="ic sm" />{{ t("打开命令记录") }}</Btn>
      </div>
      <div class="st-row foot">
        <span class="st-sub st-snap-note">{{ t("命令的输出每条最多存 64 KB，更长的会截断") }}</span>
        <Btn variant="red-soft" size="sm" :disabled="!stats?.count" @click="confirm = true"><Trash2 class="ic sm" />{{ t("清空全部记录") }}</Btn>
      </div>
    </div>
  </section>
  <ConfirmDialog
    :open="confirm"
    :title="t('清空全部命令记录？')"
    :desc="t('共 {n} 条记录（{size}）会被删除，包括写了备注的。svn 本身和工作副本不受影响。', { n: stats?.count ?? 0, size: stats ? size(stats.size_bytes) : '—' })"
    :icon="Trash2"
    :confirm-label="t('清空')"
    :busy="busy"
    @confirm="clearAll"
    @close="confirm = false"
  />
</template>
