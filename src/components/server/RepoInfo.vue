<script setup lang="ts">
import { FolderOpen, Trash2 } from "lucide-vue-next";
import { computed } from "vue";
import { revealInFolder } from "../../api/bridge";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import { fullDateTime, formatBytes } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import CopyBtn from "./CopyBtn.vue";

const sv = useServerStore();
const r = computed(() => sv.repoInfo);
const finder = computed(() => (platformName.value === "windows" ? "资源管理器" : "访达"));
const trash = computed(() => (platformName.value === "windows" ? "回收站" : "废纸篓"));
const ANON: Record<string, string> = { none: "不允许", read: "只读", write: "可读写" };
const AUTH: Record<string, string> = { none: "不允许", read: "只读", write: "按权限规则" };
const rel = (p: string | null) => (p ? p.replace(/^(\.\.\/)+/, "").replace(/^\.\//, "") : "");
</script>

<template>
  <div v-if="r" class="sv-row" style="align-items: flex-start">
    <div class="paper" style="flex: 1.5">
      <div class="ph"><h3>仓库信息</h3></div>
      <div class="kvc">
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
    <div class="sv-in" style="flex: 1">
      <div class="paper">
        <div class="ph"><h3>访问设置</h3><span class="sp" /><span class="cmd-hint">conf/svnserve.conf</span></div>
        <div class="kvc">
          <div class="kvr"><span>匿名访问</span><span>{{ ANON[r.anon_access ?? ""] ?? r.anon_access ?? "默认" }}</span><span /></div>
          <div class="kvr"><span>登录用户</span><span>{{ AUTH[r.auth_access ?? ""] ?? r.auth_access ?? "默认" }}</span><span /></div>
          <div class="kvr"><span>账号文件</span><span class="mono">{{ rel(r.password_db) || "conf/passwd" }}</span><span /></div>
          <div class="kvr"><span>权限文件</span><span class="mono">{{ rel(r.authz_db) || "conf/authz" }}</span><span /></div>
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
