<script setup lang="ts">
import { Check, CircleAlert, Database, Download, HardDriveUpload, Plus, Upload } from "lucide-vue-next";
import { onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { backupList } from "../../api/server";
import type { BackupEntry } from "../../api/types";
import { useServerStore } from "../../stores/server";
import { formatBytes, relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import { useDumpStore } from "../../stores/dump";
import { t } from "../../i18n";

/** 节点概览下半部分：仓库表和最近备份（本机和远程相同）。 */
const sv = useServerStore();
const dumps = useDumpStore();
const router = useRouter();
const recent = ref<BackupEntry[]>([]);

async function loadRecent() {
  try {
    recent.value = (await backupList(sv.nodeId)).sort((a, b) => (b.time ?? 0) - (a.time ?? 0)).slice(0, 4);
  } catch {
    recent.value = [];
  }
}
onMounted(loadRecent);
watch(() => [sv.repos.length, sv.nodeId], loadRecent);

const lastOf = (r: { last_date: string | null; last_author: string | null }) => (r.last_date ? relativeDateTime(r.last_date) : "");
const HOW: Record<string, string> = {
  get manual() { return ""; },
  get scheduled() { return t("定时"); },
  get "before-restore"() { return t("恢复前"); },
  get "before-delete"() { return t("删除前"); },
};
const bakText = (b: BackupEntry) => `${b.time ? relativeDateTime(new Date(b.time * 1000).toISOString()) : ""}${b.ok ? t("，{size}", { size: formatBytes(b.size_bytes) }) : t("，没有完成：{error}", { error: b.error ?? "" })}${HOW[b.how] ? t("（{how}）", { how: HOW[b.how] }) : ""}`;
const openRepo = (n: string) => void router.push(`/server/${encodeURIComponent(sv.nodeId)}/repo/${encodeURIComponent(n)}`);
</script>

<template>
<div class="sv-row">
  <div class="paper sv-repos" style="flex: 1.75">
    <div class="ph"><h3>{{ t("仓库", { ctx: "heading" }) }}</h3><span class="ct">{{ sv.repos.length }}</span><span class="sp" /><Btn variant="out" size="sm" @click="dumps.dlg = { kind: 'import', node: sv.nodeId }"><Upload class="ic sm" />{{ t("从文件导入…") }}</Btn><Btn variant="out" size="sm" @click="sv.dlg = { kind: 'newRepo' }"><Plus class="ic sm" />{{ t("新建仓库") }}</Btn></div>
    <table v-if="sv.repos.length" class="tbl">
      <thead><tr><th>{{ t("名称") }}</th><th class="r">{{ t("大小") }}</th><th class="r">{{ t("最新版本", { ctx: "column" }) }}</th><th class="hide-min">{{ t("最后提交") }}</th><th class="r" :aria-label="t('操作')" /></tr></thead>
      <tbody>
        <tr v-for="r in sv.repos" :key="r.name" :class="{ new: sv.newRepoName === r.name }" @click="openRepo(r.name)">
          <td><div class="rp-n"><span class="rp-ic"><Database /></span><span style="min-width: 0"><b>{{ r.name }}</b><span class="ell">{{ r.path }}</span></span></div></td>
          <td class="r num">{{ formatBytes(r.size_bytes) }}</td>
          <td class="r num">{{ r.youngest != null ? `r${r.youngest}` : "" }}</td>
          <td class="hide-min"><span>{{ lastOf(r) }}</span> <span class="sv-who mono">{{ r.last_author ?? "" }}</span></td>
          <td class="r"><Btn variant="ghost" size="xs" class="edge" :aria-label="t('导出仓库 {name}', { name: r.name })" @click.stop="dumps.dlg = { kind: 'export', node: sv.nodeId, repo: r.name }"><Download class="ic" />{{ t("导出…") }}</Btn></td>
        </tr>
      </tbody>
    </table>
    <div v-else class="li"><span class="t"><span>{{ t("这个文件夹下还没有仓库。点「新建仓库」建第一个。") }}</span></span></div>
  </div>
  <div class="paper" style="flex: 1">
    <div class="ph"><h3>{{ t("最近备份") }}</h3><span class="sp" /></div>
    <div v-for="b in recent" :key="b.repo + b.id" class="li">
      <span :class="['li-ic', b.ok ? 'ok' : 'red']"><Check v-if="b.ok" /><CircleAlert v-else /></span>
      <span class="t"><b class="mono">{{ b.repo }}</b><span>{{ bakText(b) }}</span></span>
    </div>
    <div v-if="!recent.length" class="li"><span class="t"><span>{{ t("还没有备份。在仓库页的「备份」里可以立即备份。") }}</span></span></div>
    <div class="pf"><HardDriveUpload class="ic sm" /><span class="mono ell">{{ sv.node?.backup_dir }}</span></div>
  </div>
</div>
</template>
