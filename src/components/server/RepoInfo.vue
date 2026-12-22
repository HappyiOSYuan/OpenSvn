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
const finder = computed(() => (platformName.value === "windows" ? "资源管理器" : "访达"));
const trash = computed(() => (platformName.value === "windows" ? "回收站" : "废纸篓"));
const ANON: Record<string, string> = { none: "不允许", read: "只读", write: "可读写" };
const AUTH: Record<string, string> = { none: "不允许", read: "只读", write: "按权限规则" };
const rel = (p: string | null) => (p ? p.replace(/^(\.\.\/)+/, "").replace(/^\.\//, "") : "");
</script>

<template>
  <div v-if="r" class="sv-row" style="align-items: flex-start">
    <div class="sv-in" style="flex: 1.5">
    <div class="paper">
      <div class="ph"><h3>仓库信息</h3></div>
      <div class="kvc">
        <div class="kvr">
          <span>仓库备注</span>
          <div style="min-width: 0"><NoteEdit :text="notes.repos[r.name] ?? ''" :label="`仓库 ${r.name} 的备注`" placeholder="添加仓库备注（仅 OpenSvn 显示，最多 100 字）" :save="saveNote" /></div>
          <span />
        </div>
        <div v-if="notes.warning" class="kvr"><span /><span class="sv-fe">{{ notes.warning }}</span><span /></div>
        <div class="kvr"><span>地址</span><span class="mono">{{ sv.repoUrls?.lan[0] ?? sv.repoUrls?.local }}</span><CopyBtn :text="sv.repoUrls?.lan[0] ?? sv.repoUrls?.local ?? ''" title="复制地址" /></div>
        <div v-if="sv.repoUrls?.lan[0]" class="kvr"><span>本机地址</span><span class="mono">{{ sv.repoUrls?.local }}</span><CopyBtn :text="sv.repoUrls?.local ?? ''" title="复制地址" /></div>
        <div class="kvr"><span>位置</span><span class="mono">{{ r.path }}</span><CopyBtn v-if="sv.isRemote" :text="r.path" title="复制服务器上的路径" /><Btn v-else variant="ghost" size="xs" icon :title="`在${finder}中显示`" :aria-label="`在${finder}中显示`" @click="revealInFolder(r.path)"><FolderOpen class="ic" /></Btn></div>
        <div class="kvr">
          <span>最新版本</span>
          <span class="vv"><span class="mono">{{ r.youngest != null ? `r${r.youngest}` : "还没有提交" }}</span><small v-if="r.last_date">{{ fullDateTime(r.last_date) }}  <span class="mono">{{ r.last_author }}</span>：{{ r.last_message }}</small></span><span />
        </div>
        <div class="kvr"><span>大小</span><span class="mono">{{ formatBytes(r.size_bytes) }}</span><span /></div>
        <div class="kvr"><span>UUID</span><span class="mono">{{ r.uuid }}</span><CopyBtn :text="r.uuid ?? ''" title="复制 UUID" /></div>
        <div v-if="r.fs_format != null" class="kvr"><span>格式</span><span class="vv">FSFS，格式 {{ r.fs_format }}</span><span /></div>
      </div>
    </div>
    <div class="paper">
      <div class="ph">
        <h3>完整性检查</h3>
        <span class="sp" />
        <Btn variant="link" size="xs" @click="router.push(`/server/${encodeURIComponent(sv.nodeId)}/verify`)">查看所有仓库检查</Btn>
      </div>
      <div v-if="run" class="vc">
        <div class="vc-h">
          <span class="li-ic pri"><LoaderCircle class="ic spin" /></span>
          <span class="vc-t"><b>正在校验仓库数据</b><span>离开此页面后会在底部状态舱继续显示进度</span></span>
          <Btn variant="red-soft" size="sm" :disabled="run.cancelling" @click="verify.cancel(sv.nodeId, r.name)"><Square class="ic sm" />取消</Btn>
        </div>
        <div class="prog-wrap">
          <div class="prog-meta"><span>{{ run.cancelling ? "正在取消" : `正在检查 ${checkText(run)}` }}</span><span v-if="checkPct(run) !== null">{{ checkPct(run) }}%</span></div>
          <div :class="['prog-track', { ind: checkPct(run) === null }]"><div class="prog-fill" :style="{ width: `${checkPct(run) ?? 30}%` }" /></div>
        </div>
      </div>
      <div v-else class="vc">
        <div class="vc-h">
          <span :class="['li-ic', result ? (result.ok ? 'ok' : 'red') : '']"><CircleCheck v-if="result?.ok" class="ic" /><ShieldAlert v-else-if="result" class="ic" /><Clock v-else class="ic" /></span>
          <span v-if="result?.ok" class="vc-t"><b>仓库数据完好（r0 至 r{{ result.revisions }}）</b><span>上次检查：{{ checkedAt(result) }}</span></span>
          <span v-else-if="result" class="vc-t"><b class="bad">发现问题（{{ failedText(result) }}）</b><span>上次检查：{{ checkedAt(result) }}</span></span>
          <span v-else class="vc-t"><b>从没检查过</b><span>运行 svnadmin verify 检查全部历史版本是否完好</span></span>
          <span :title="why">
            <Btn :variant="result ? 'out' : 'primary'" size="sm" :disabled="!!why" @click="verify.start(sv.nodeId, r.name)">
              <RefreshCw v-if="result" class="ic sm" /><Play v-else class="ic sm inv" />{{ result ? "重新检查" : "开始检查" }}
            </Btn>
          </span>
        </div>
        <div v-if="check && check.id !== null" class="sv-fh"><CircleAlert class="ic xs" /> {{ why }}</div>
        <VerifyError v-if="result && !result.ok" :title="`svnadmin verify 原文`" :result="result" />
      </div>
    </div>
    </div>
    <div class="sv-in" style="flex: 1">
      <div class="paper">
        <div class="ph"><h3>访问设置</h3><span class="sp" /><span class="cmd-hint">conf/svnserve.conf</span></div>
        <div class="kvc">
          <div class="kvr"><span>匿名访问</span><span>{{ ANON[r.anon_access ?? ""] ?? r.anon_access ?? "默认" }}</span><span /></div>
          <div class="kvr"><span>登录用户</span><span>{{ AUTH[r.auth_access ?? ""] ?? r.auth_access ?? "默认" }}</span><span /></div>
          <div class="kvr"><span>账号文件</span><span class="mono">{{ rel(r.password_db) || "conf/passwd" }}</span><span /></div>
          <div class="kvr"><span>权限文件</span><span class="mono">{{ rel(r.authz_db) || "未配置（不使用权限文件）" }}</span><span /></div>
        </div>
      </div>
      <div class="paper">
        <div class="danger-r">
          <span class="t"><b>导出仓库</b><span>把版本历史保存为可迁移的导出文件（dump），适合换服务器或归档；不包含钩子、权限和用户设置。</span></span>
          <Btn variant="out" size="sm" @click="dumps.dlg = { kind: 'export', node: sv.nodeId, repo: r.name }"><Download class="ic sm" />导出仓库…</Btn>
        </div>
      </div>
      <div class="paper">
        <div class="danger-r">
          <span class="t"><b>删除仓库</b><span>{{ sv.isRemote ? "远程服务器上没有废纸篓，删除后只能从备份恢复" : `仓库目录会移到${trash}` }}</span></span>
          <Btn variant="red-soft" size="sm" @click="sv.dlg = { kind: 'delRepo' }"><Trash2 class="ic sm" />删除…</Btn>
        </div>
      </div>
    </div>
  </div>
</template>
