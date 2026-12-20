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
    pod.result({ wcPath: null, tone: "ok", title: `已清空 ${n} 条命令记录`, ttl: 3000 });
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
    <h2 class="st-h">命令记录<span class="set-hs">OpenSvn 运行过的 svn 命令，只存在这台电脑上</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div>
          <div class="st-l">保留多久</div>
          <div class="st-sub">写了备注的记录不会被清理；密码在写进记录前就打了码</div>
        </div>
        <Seg :model-value="String(settings.cmdlogDays)" :options="[{ value: '7', label: '7 天' }, { value: '30', label: '30 天' }, { value: '90', label: '90 天' }]" aria-label="保留多久" @update:model-value="settings.setCmdlogDays(Number($event) as 7 | 30 | 90)" />
      </div>
      <div class="st-row">
        <div>
          <div class="st-l">现在存了</div>
          <div class="st-sub">{{ stats ? `${stats.count} 条，${size(stats.size_bytes)}` : "—" }}</div>
        </div>
        <Btn variant="out" size="sm" @click="open"><ScrollText class="ic sm" />打开命令记录</Btn>
      </div>
      <div class="st-row foot">
        <span class="st-sub st-snap-note">命令的输出每条最多存 64 KB，更长的会截断</span>
        <Btn variant="red-soft" size="sm" :disabled="!stats?.count" @click="confirm = true"><Trash2 class="ic sm" />清空全部记录</Btn>
      </div>
    </div>
  </section>
  <ConfirmDialog
    :open="confirm"
    title="清空全部命令记录？"
    :desc="`共 ${stats?.count ?? 0} 条记录（${stats ? size(stats.size_bytes) : '—'}）会被删除，包括写了备注的。svn 本身和工作副本不受影响。`"
    :icon="Trash2"
    confirm-label="清空"
    :busy="busy"
    @confirm="clearAll"
    @close="confirm = false"
  />
</template>
