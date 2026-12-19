<script setup lang="ts">
import {
  BrickWallFire, Check, CircleAlert, Database, Download, ExternalLink, Folder, FolderOpen, HardDriveUpload, Monitor, Play, Plus, Power,
  RefreshCw, Settings2, Square, Terminal, X,
} from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { openDialog } from "../api/bridge";
import { backupList } from "../api/server";
import type { BackupEntry } from "../api/types";
import CopyBtn from "../components/server/CopyBtn.vue";
import Btn from "../components/ui/Btn.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import { useServerStore } from "../stores/server";
import { useSvnStore } from "../stores/svn";
import { formatBytes, relativeDateTime } from "../utils/format";
import "../styles/setup.css";

const sv = useServerStore();
const svn = useSvnStore();
const router = useRouter();

const node = computed(() => sv.node);
const st = computed(() => sv.localState);
const recent = ref<BackupEntry[]>([]);
const refreshing = ref(false);

async function loadRecent() {
  try {
    recent.value = (await backupList("local")).sort((a, b) => (b.time ?? 0) - (a.time ?? 0)).slice(0, 4);
  } catch {
    recent.value = [];
  }
}
onMounted(async () => {
  if (!sv.loaded) await sv.load();
  else void sv.refreshRepos();
  void loadRecent();
  void sv.listenSchedule();
});
watch(() => sv.repos.length, loadRecent);

const route = useRoute();
function onFocus() {
  if (route.path.startsWith("/server") && sv.loaded) void sv.refreshCurrent();
}
onMounted(() => window.addEventListener("focus", onFocus));
onBeforeUnmount(() => window.removeEventListener("focus", onFocus));

async function refresh() {
  refreshing.value = true;
  await sv.load(true);
  await loadRecent();
  refreshing.value = false;
}

// ---- 第一次设置 ----
const root = ref("");
const port = ref("3690");
watch(
  () => sv.node,
  (n) => {
    if (n && !root.value) root.value = n.root;
    if (n) port.value = String(n.port);
  },
  { immediate: true },
);
const portOk = computed(() => /^\d+$/.test(port.value) && Number(port.value) > 0 && Number(port.value) < 65536);
async function pickRoot() {
  const p = await openDialog({ directory: true, title: "选择放仓库的文件夹", defaultPath: root.value || undefined });
  if (typeof p === "string") root.value = p;
}
async function setupStart() {
  if (!portOk.value || !root.value.trim()) return;
  await sv.saveConf({ root: root.value.trim(), port: Number(port.value) });
  await sv.start();
}

// ---- 找不到 svnserve ----
const installing = computed(() => svn.installPhase === "running");
const install = computed(() => sv.tools?.install ?? null);
const missingNames = computed(() => sv.tools?.missing ?? []);
const BREW = "brew install subversion";
async function runInstall() {
  const code = await svn.startInstall();
  if (code === 0) await sv.afterInstall();
}
function openUrl(u: string | null | undefined) {
  if (u) window.open(u, "_blank");
}

// ---- 状态文字 ----
const uptime = computed(() => {
  const s = sv.status?.uptime_secs;
  if (s == null) return "";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h} 小时 ${m} 分` : `${Math.max(m, 1)} 分钟`;
});
const heroTitle = computed(() =>
  st.value === "running" ? "svnserve 正在运行" : st.value === "starting" ? "正在启动 svnserve" : st.value === "busy" ? "svnserve 没能启动" : st.value === "external" ? "svnserve 已在系统里运行" : "svnserve 已停止",
);
const heroSub = computed(() => {
  if (st.value === "running") return `随 OpenSvn 退出而停止。已运行 ${uptime.value}。`;
  if (st.value === "busy") return `端口 ${sv.status?.port ?? node.value?.port} 已经被别的程序占用。`;
  if (st.value === "external") return "这个 svnserve 不是 OpenSvn 启动的，OpenSvn 不会停止它。";
  return "其他人现在连不上这台电脑上的仓库。";
});
const dotKind = computed(() => (st.value === "running" || st.value === "external" ? "" : st.value === "busy" ? "bad" : "off"));
const showAddr = computed(() => sv.status?.local_url ?? "svn://127.0.0.1");
const lanAddr = computed(() => sv.status?.lan_urls[0] ?? "");
const altPort = computed(() => (node.value?.port ?? 3690) + 1);
const portNote = "svnserve: E000048: Can't bind server socket: Address already in use";

const lastOf = (r: { last_date: string | null; last_author: string | null }) => (r.last_date ? relativeDateTime(r.last_date) : "");
const bakText = (b: BackupEntry) => `${b.time ? relativeDateTime(new Date(b.time * 1000).toISOString()) : ""}${b.ok ? `，${formatBytes(b.size_bytes)}` : `，没有完成：${b.error ?? ""}`}`;
const openRepo = (n: string) => void router.push(`/server/repo/${encodeURIComponent(n)}`);
</script>

<template>
  <div class="bar">
    <span class="tile-s"><Monitor /></span>
    <h1>{{ node?.name ?? "这台电脑" }}</h1>
    <span class="sub ell hide-min">本机节点，当前系统用户就是管理员</span>
    <span class="sp" />
    <Btn variant="glass" icon title="刷新" aria-label="刷新" @click="refresh"><RefreshCw :class="['ic', { spin: refreshing }]" /></Btn>
  </div>

  <div v-if="!sv.loaded" class="sv-loading">正在读取本机服务…</div>
  <div v-else-if="sv.loadError && !node" class="sv-scroll">
    <ErrorState title="读取本机节点失败" :detail="sv.loadError.message"><Btn variant="primary" @click="refresh"><RefreshCw class="ic sm inv" />重试</Btn></ErrorState>
  </div>

  <!-- 找不到 svnserve -->
  <div v-else-if="st === 'nf'" class="sv-scroll">
    <div class="setup">
      <div class="su-ic warn"><Terminal /></div>
      <h1>没有找到 {{ missingNames.join("、") }}</h1>
      <p>本机节点要用 svnadmin 建仓库、用 svnserve 对外提供访问。它们和 svn 在同一个 Subversion 安装包里，需要带服务端工具的 Subversion 发行版。</p>
      <div class="su-scan" style="width: auto; margin-bottom: 12px">
        <div v-for="t in sv.tools?.tools ?? []" :key="t.name" :class="['su-sc', { done: !!t.found }]">
          <span class="su-sc-i"><Check v-if="t.found" /><X v-else /></span>
          <span class="mono">{{ t.name }}</span>
          <span class="su-sc-r">{{ t.found ? `${t.found.version}  ${t.found.path}` : t.required ? "没有找到" : "没有找到（可选）" }}</span>
        </div>
      </div>
      <template v-if="install?.method === 'brew'">
        <div class="su-card sv-card">
          <div class="su-oh"><b>用 Homebrew 安装</b><span class="su-tag">推荐</span></div>
          <p>{{ install.note || "安装在你自己的 Homebrew 目录里，不需要管理员密码，装好后 svn、svnadmin、svnserve 都在。" }}</p>
          <div class="su-cmd"><span class="mono">{{ install.command ?? BREW }}</span><CopyBtn :text="install.command ?? BREW" title="复制命令" /></div>
        </div>
        <div v-if="installing || svn.installPhase === 'failed'" class="su-log" style="margin-bottom: 10px">
          <div v-for="(l, i) in svn.installLog" :key="i" :class="/^==>/.test(l.line) || l.line.startsWith('$') ? 'h' : l.stream === 'stderr' ? 'e' : ''">{{ l.line }}</div>
        </div>
      </template>
      <template v-else-if="install">
        <div class="su-card sv-card">
          <div class="su-oh"><b>安装 Subversion</b></div>
          <p>{{ install.note }}</p>
          <div v-if="install.command" class="su-cmd"><span class="mono">{{ install.command }}</span><CopyBtn :text="install.command" title="复制命令" /></div>
        </div>
      </template>
      <div class="su-acts" style="justify-content: flex-start">
        <Btn v-if="install?.method === 'brew'" variant="primary" size="big" :loading="installing" @click="runInstall"><Download v-if="!installing" class="ic inv" />一键安装</Btn>
        <Btn v-if="install?.url" variant="out" size="big" @click="openUrl(install?.url)"><ExternalLink class="ic" />打开官方 Apache Subversion 二进制包页面</Btn>
        <Btn variant="out" size="big" @click="sv.dlg = { kind: 'conf' }"><FolderOpen class="ic" />手动指定位置…</Btn>
        <Btn :variant="install?.method === 'brew' || install?.url ? 'out' : 'primary'" size="big" @click="refresh"><RefreshCw class="ic" />重新检测</Btn>
      </div>
      <div class="su-note">刚装完的话，可能要重新打开 OpenSvn 才能读到新的 PATH。</div>
    </div>
  </div>

  <!-- 第一次设置 -->
  <div v-else-if="st === 'setup'" class="sv-scroll">
    <div class="setup">
      <div class="su-ic"><Monitor /></div>
      <h1>在这台电脑上提供 svn 服务</h1>
      <p>选一个放仓库的文件夹，OpenSvn 会用 svnserve 把里面的仓库开放给局域网里的同事。svnserve 作为 OpenSvn 的子进程运行，退出 OpenSvn 时一起停止。</p>
      <div class="su-card sv-card">
        <div class="sv-form">
          <div class="field">
            <label class="label" for="sv-root">仓库根目录</label>
            <div class="input-row">
              <input id="sv-root" v-model="root" class="input mono" type="text" spellcheck="false" />
              <Btn variant="out" size="sm" @click="pickRoot"><FolderOpen class="ic sm" />选择</Btn>
            </div>
            <span class="sv-fh">这个文件夹下的每个仓库都会开放出去。之后新建的仓库也放在这里。</span>
          </div>
          <div class="field" style="max-width: 200px">
            <label class="label" for="sv-port">端口</label>
            <input id="sv-port" v-model="port" :class="['input mono', { err: !portOk }]" type="text" inputmode="numeric" />
            <span class="sv-fh">svn:// 的默认端口，一般不用改</span>
          </div>
        </div>
      </div>
      <div class="su-acts" style="justify-content: flex-start"><Btn variant="primary" size="big" :loading="sv.starting" :disabled="!portOk || !root.trim()" @click="setupStart"><Play class="ic inv" />启动 svnserve</Btn></div>
      <div class="muted" style="font-size: 12px; margin-top: 12px">将执行 <span class="mono">svnserve -d --foreground -r {{ root }} --listen-port {{ port }}</span></div>
    </div>
  </div>

  <!-- 概览 -->
  <div v-else class="sv-scroll">
    <div class="sv-in">
      <div class="svc">
        <div class="svc-top">
          <div class="svc-main">
            <div :key="sv.swapKey" :class="['svc-st', { swap: sv.swapKey > 0 }]">
              <i :class="['live big', dotKind]" />
              <h2>{{ heroTitle }}</h2>
              <span v-if="st === 'running'" class="tag neu">前台进程</span>
            </div>
            <p class="svc-sub">{{ heroSub }}</p>
            <div class="svc-facts">
              <span class="fact-c">版本 <b>{{ sv.svnVersion }}</b></span>
              <span class="fact-c">端口 <b>{{ sv.status?.port ?? node?.port }}</b></span>
              <span class="fact-c"><Folder /><b class="ell" style="max-width: 280px">{{ sv.status?.root ?? node?.root }}</b></span>
              <span class="fact-c hide-min"><Database /><b>{{ sv.repos.length }}</b> 个仓库</span>
            </div>
            <div v-if="st === 'busy'" class="note red" style="margin: 14px 0 0 22px">
              <CircleAlert class="ic" />
              <span><b>端口 {{ sv.status?.port }} 被别的程序占用，不是 OpenSvn 启动的</b>
                <span class="mono" style="display: block; font-size: 11px; margin-top: 3px">{{ portNote }}</span>
                <span style="display: block; margin-top: 2px">可能是之前用命令行手动启动的。可以先在终端里结束它，或者换一个端口。</span></span>
            </div>
            <div class="svc-acts" style="margin: 16px 0 0 22px">
              <Btn v-if="st === 'running'" variant="out" @click="sv.stop()"><Square class="ic sm" />停止</Btn>
              <Btn v-else-if="st === 'busy'" variant="primary" @click="sv.useOtherPort(altPort)"><Play class="ic sm inv" />改用 {{ altPort }} 启动</Btn>
              <Btn v-else-if="st !== 'external'" variant="primary" :loading="st === 'starting'" @click="sv.start()"><Play v-if="st !== 'starting'" class="ic sm inv" />{{ st === "starting" ? "正在启动…" : "启动" }}</Btn>
              <Btn v-if="st !== 'external'" variant="link" @click="sv.dlg = { kind: 'conf' }"><Settings2 class="ic sm" />更改端口或根目录…</Btn>
            </div>
          </div>
          <div class="addr">
            <div :class="['addr-r', { dim: st !== 'running' && st !== 'external' }]"><span class="k">本机</span><span class="v">{{ showAddr }}<i>/&lt;仓库&gt;</i></span><CopyBtn :text="`${showAddr}/`" title="复制地址" /></div>
            <div v-if="lanAddr" :class="['addr-r', { dim: st !== 'running' && st !== 'external' }]"><span class="k">局域网</span><span class="v">{{ lanAddr }}<i>/&lt;仓库&gt;</i></span><CopyBtn :text="`${lanAddr}/`" title="复制地址" /></div>
          </div>
        </div>
        <div class="svc-perm">
          <div class="perm"><span class="perm-ic"><Power /></span><span class="perm-t"><b>开机自动运行</b><span>需要你在系统里确认，OpenSvn 只生成配置</span></span><Btn variant="out" size="sm" @click="sv.dlg = { kind: 'autostart' }">生成配置…</Btn></div>
          <div class="perm"><span class="perm-ic"><BrickWallFire /></span><span class="perm-t"><b>防火墙</b><span>局域网里的电脑连不上时，看放行方法</span></span><Btn variant="out" size="sm" @click="sv.dlg = { kind: 'firewall' }">放行方法…</Btn></div>
        </div>
      </div>

      <div class="sv-row">
        <div class="paper" style="flex: 1.75">
          <div class="ph"><h3>仓库</h3><span class="ct">{{ sv.repos.length }}</span><span class="sp" /><Btn variant="out" size="sm" @click="sv.dlg = { kind: 'newRepo' }"><Plus class="ic sm" />新建仓库</Btn></div>
          <table v-if="sv.repos.length" class="tbl">
            <thead><tr><th>名称</th><th class="r">大小</th><th class="r">最新版本</th><th class="hide-min">最后提交</th></tr></thead>
            <tbody>
              <tr v-for="r in sv.repos" :key="r.name" :class="{ new: sv.newRepoName === r.name }" @click="openRepo(r.name)">
                <td><div class="rp-n"><span class="rp-ic"><Database /></span><span style="min-width: 0"><b>{{ r.name }}</b><span class="ell">{{ r.path }}</span></span></div></td>
                <td class="r num">{{ formatBytes(r.size_bytes) }}</td>
                <td class="r num">{{ r.youngest != null ? `r${r.youngest}` : "" }}</td>
                <td class="hide-min"><span>{{ lastOf(r) }}</span> <span class="who mono">{{ r.last_author ?? "" }}</span></td>
              </tr>
            </tbody>
          </table>
          <div v-else class="li"><span class="t"><span>这个文件夹下还没有仓库。点「新建仓库」建第一个。</span></span></div>
        </div>
        <div class="paper" style="flex: 1">
          <div class="ph"><h3>最近备份</h3><span class="sp" /></div>
          <div v-for="b in recent" :key="b.repo + b.id" class="li">
            <span :class="['li-ic', b.ok ? 'ok' : 'red']"><Check v-if="b.ok" /><CircleAlert v-else /></span>
            <span class="t"><b class="mono">{{ b.repo }}</b><span>{{ bakText(b) }}</span></span>
          </div>
          <div v-if="!recent.length" class="li"><span class="t"><span>还没有备份。在仓库页的「备份」里可以立即备份。</span></span></div>
          <div class="pf"><HardDriveUpload class="ic sm" /><span class="mono ell">{{ node?.backup_dir }}</span></div>
        </div>
      </div>
    </div>
  </div>
</template>
