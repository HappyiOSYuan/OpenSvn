<script setup lang="ts">
import { CircleAlert, CircleCheck, Clock, Download, FolderOpen, LoaderCircle, Play, RefreshCw, ShieldAlert, Square, Trash2 } from "lucide-vue-next";
import { computed, watch } from "vue";
import { useRouter } from "vue-router";
import { revealInFolder } from "../../api/bridge";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import { fullDateTime, formatBytes } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import CopyBtn from "./CopyBtn.vue";
import NoteEdit from "./NoteEdit.vue";
import VerifyError from "./VerifyError.vue";
import { usePeopleStore } from "../../stores/people";
import { useVerifyStore } from "../../stores/verify";
import { useDumpStore } from "../../stores/dump";
import { checkedAt, checkPct, checkText, failedText } from "../../utils/verify";
import { t } from "../../i18n";

const sv = useServerStore();
const dumps = useDumpStore();
const r = computed(() => sv.repoInfo);

const router = useRouter();
const people = usePeopleStore();
const verify = useVerifyStore();
const notes = computed(() => people.notesOf(sv.nodeId));
watch(
  () => [sv.nodeId, r.value?.name] as const,
  ([node, name]) => {
    if (!name) return;
    void people.loadNotes(node);
    verify.listen();
    void verify.refresh(node).catch(() => {});
  },
  { immediate: true },
);
const saveNote = (text: string) => people.saveNote(sv.nodeId, "repo", r.value?.name ?? "", text);
const check = computed(() => (r.value ? verify.checkOf(sv.nodeId, r.value.name) : null));
/** The check of the repository itself; a running backup check only blocks the button. */
const run = computed(() => (check.value && check.value.id === null ? check.value : null));
const result = computed(() => (r.value ? verify.resultOf(sv.nodeId, r.value.name) : null));
const why = computed(() => (r.value ? verify.blockedWhy(sv.nodeId, r.value.name) : ""));
const finder = computed(() => (platformName.value === "windows" ? t("资源管理器") : t("访达")));
const trash = computed(() => (platformName.value === "windows" ? t("回收站") : t("废纸篓")));
const ANON: Record<string, string> = {
  get none() { return t("不允许"); },
  get read() { return t("只读"); },
  get write() { return t("可读写"); },
};
const AUTH: Record<string, string> = {
  get none() { return t("不允许"); },
  get read() { return t("只读"); },
  get write() { return t("按权限规则"); },
};
const rel = (p: string | null) => (p ? p.replace(/^(\.\.\/)+/, "").replace(/^\.\//, "") : "");
</script>

<template>
  <div v-if="r" class="sv-row" style="align-items: flex-start">
    <div class="sv-in" style="flex: 1.5">
    <div class="paper">
      <div class="ph"><h3>{{ t("仓库信息") }}</h3></div>
      <div class="kvc">
        <div class="kvr">
          <span>{{ t("仓库备注") }}</span>
          <div style="min-width: 0"><NoteEdit :text="notes.repos[r.name] ?? ''" :label="t('仓库 {name} 的备注', { name: r.name })" :placeholder="t('添加仓库备注（仅 OpenSvn 显示，最多 100 字）')" :save="saveNote" /></div>
          <span />
        </div>
        <div v-if="notes.warning" class="kvr"><span /><span class="sv-fe">{{ notes.warning }}</span><span /></div>
        <div class="kvr"><span>{{ t("地址") }}</span><span class="mono">{{ sv.repoUrls?.lan[0] ?? sv.repoUrls?.local }}</span><CopyBtn :text="sv.repoUrls?.lan[0] ?? sv.repoUrls?.local ?? ''" :title="t('复制地址')" /></div>
        <div v-if="sv.repoUrls?.lan[0]" class="kvr"><span>{{ t("本机地址") }}</span><span class="mono">{{ sv.repoUrls?.local }}</span><CopyBtn :text="sv.repoUrls?.local ?? ''" :title="t('复制地址')" /></div>
        <div class="kvr"><span>{{ t("位置") }}</span><span class="mono">{{ r.path }}</span><CopyBtn v-if="sv.isRemote" :text="r.path" :title="t('复制服务器上的路径')" /><Btn v-else variant="ghost" size="xs" icon :title="t('在{app}中显示', { app: finder })" :aria-label="t('在{app}中显示', { app: finder })" @click="revealInFolder(r.path)"><FolderOpen class="ic" /></Btn></div>
        <div class="kvr">
          <span>{{ t("最新版本", { ctx: "column" }) }}</span>
          <span class="vv"><span class="mono">{{ r.youngest != null ? `r${r.youngest}` : t("还没有提交") }}</span><small v-if="r.last_date">{{ fullDateTime(r.last_date) }}  <span class="mono">{{ r.last_author }}</span>{{ t("：") }}{{ r.last_message }}</small></span><span />
        </div>
        <div class="kvr"><span>{{ t("大小") }}</span><span class="mono">{{ formatBytes(r.size_bytes) }}</span><span /></div>
        <div class="kvr"><span>UUID</span><span class="mono">{{ r.uuid }}</span><CopyBtn :text="r.uuid ?? ''" :title="t('复制 UUID')" /></div>
        <div v-if="r.fs_format != null" class="kvr"><span>{{ t("格式") }}</span><span class="vv">{{ t("FSFS，格式 {n}", { n: r.fs_format }) }}</span><span /></div>
      </div>
    </div>
    <div class="paper">
      <div class="ph">
        <h3>{{ t("完整性检查") }}</h3>
        <span class="sp" />
        <Btn variant="link" size="xs" @click="router.push(`/server/${encodeURIComponent(sv.nodeId)}/verify`)">{{ t("查看所有仓库检查") }}</Btn>
      </div>
      <div v-if="run" class="vc">
        <div class="vc-h">
          <span class="li-ic pri"><LoaderCircle class="ic spin" /></span>
          <span class="vc-t"><b>{{ t("正在校验仓库数据") }}</b><span>{{ t("离开此页面后会在底部状态舱继续显示进度") }}</span></span>
          <Btn variant="red-soft" size="sm" :disabled="run.cancelling" @click="verify.cancel(sv.nodeId, r.name)"><Square class="ic sm" />{{ t("取消") }}</Btn>
        </div>
        <div class="prog-wrap">
          <div class="prog-meta"><span>{{ run.cancelling ? t("正在取消") : t("正在检查 {what}", { what: checkText(run) }) }}</span><span v-if="checkPct(run) !== null">{{ checkPct(run) }}%</span></div>
          <div :class="['prog-track', { ind: checkPct(run) === null }]"><div class="prog-fill" :style="{ width: `${checkPct(run) ?? 30}%` }" /></div>
        </div>
      </div>
      <div v-else class="vc">
        <div class="vc-h">
          <span :class="['li-ic', result ? (result.ok ? 'ok' : 'red') : '']"><CircleCheck v-if="result?.ok" class="ic" /><ShieldAlert v-else-if="result" class="ic" /><Clock v-else class="ic" /></span>
          <span v-if="result?.ok" class="vc-t"><b>{{ t("仓库数据完好（r0 至 r{rev}）", { rev: result.revisions }) }}</b><span>{{ t("上次检查：{when}", { when: checkedAt(result) }) }}</span></span>
          <span v-else-if="result" class="vc-t"><b class="bad">{{ t("发现问题（{what}）", { what: failedText(result) }) }}</b><span>{{ t("上次检查：{when}", { when: checkedAt(result) }) }}</span></span>
          <span v-else class="vc-t"><b>{{ t("从没检查过") }}</b><span>{{ t("运行 svnadmin verify 检查全部历史版本是否完好") }}</span></span>
          <span :title="why">
            <Btn :variant="result ? 'out' : 'primary'" size="sm" :disabled="!!why" @click="verify.start(sv.nodeId, r.name)">
              <RefreshCw v-if="result" class="ic sm" /><Play v-else class="ic sm inv" />{{ result ? t("重新检查") : t("开始检查") }}
            </Btn>
          </span>
        </div>
        <div v-if="check && check.id !== null" class="sv-fh"><CircleAlert class="ic xs" /> {{ why }}</div>
        <VerifyError v-if="result && !result.ok" :title="t(`svnadmin verify 原文`)" :result="result" />
      </div>
    </div>
    </div>
    <div class="sv-in" style="flex: 1">
      <div class="paper">
        <div class="ph"><h3>{{ t("访问设置") }}</h3><span class="sp" /><span class="cmd-hint">conf/svnserve.conf</span></div>
        <div class="kvc">
          <div class="kvr"><span>{{ t("匿名访问") }}</span><span>{{ ANON[r.anon_access ?? ""] ?? r.anon_access ?? t("默认") }}</span><span /></div>
          <div class="kvr"><span>{{ t("登录用户") }}</span><span>{{ AUTH[r.auth_access ?? ""] ?? r.auth_access ?? t("默认") }}</span><span /></div>
          <div class="kvr"><span>{{ t("账号文件") }}</span><span class="mono">{{ rel(r.password_db) || "conf/passwd" }}</span><span /></div>
          <div class="kvr"><span>{{ t("权限文件") }}</span><span class="mono">{{ rel(r.authz_db) || t("未配置（不使用权限文件）") }}</span><span /></div>
        </div>
      </div>
      <div class="paper">
        <div class="danger-r">
          <span class="t"><b>{{ t("导出仓库") }}</b><span>{{ t("把版本历史保存为可迁移的导出文件（dump），适合换服务器或归档；不包含钩子、权限和用户设置。") }}</span></span>
          <Btn variant="out" size="sm" @click="dumps.dlg = { kind: 'export', node: sv.nodeId, repo: r.name }"><Download class="ic sm" />{{ t("导出仓库…") }}</Btn>
        </div>
      </div>
      <div class="paper">
        <div class="danger-r">
          <span class="t"><b>{{ t("删除仓库") }}</b><span>{{ sv.isRemote ? t("远程服务器上没有废纸篓，删除后只能从备份恢复") : t("仓库目录会移到{trash}", { trash }) }}</span></span>
          <Btn variant="red-soft" size="sm" @click="sv.dlg = { kind: 'delRepo' }"><Trash2 class="ic sm" />{{ t("删除…") }}</Btn>
        </div>
      </div>
    </div>
  </div>
</template>
