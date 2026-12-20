<script setup lang="ts">
import ErrLine from "./ErrLine.vue";
import { Check, CircleAlert, Download, ExternalLink, FolderOpen, Database, Power, RefreshCw, Settings2, Trash2, ArchiveRestore, BrickWallFire, Folder, ShieldX, Undo2, Plus } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { openDialog, saveTextFile } from "../../api/bridge";
import { serverAutostart, serverFirewall } from "../../api/server";
import { toCommandError } from "../../api/svn";
import type { ServerAutostart, ServerFirewall } from "../../api/types";
import { platformName } from "../../platform";
import { useServerStore } from "../../stores/server";
import { formatBytes, relativeDateTime } from "../../utils/format";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import CopyBtn from "./CopyBtn.vue";
import PathTree from "./PathTree.vue";
import Seg from "../ui/Seg.vue";

const sv = useServerStore();
const router = useRouter();
const kind = computed(() => sv.dlg?.kind);
const close = () => (sv.dlg = null);
const sep = computed(() => (sv.isRemote || platformName.value !== "windows" ? "/" : "\\"));
const trash = computed(() => (platformName.value === "windows" ? "回收站" : "废纸篓"));
const err = ref("");
const busy = ref(false);
watch(kind, () => {
  err.value = "";
  busy.value = false;
});

// ---- svnserve 设置 ----
const root = ref("");
const port = ref("3690");
const listen = ref<"all" | "local">("all");
const toolsDir = ref("");
const LISTEN = [
  { value: "all", label: "局域网里的电脑" },
  { value: "local", label: "只有这台电脑" },
];
watch(kind, (k) => {
  if (k === "conf") {
    root.value = sv.node?.root ?? "";
    port.value = String(sv.node?.port ?? 3690);
    listen.value = sv.node?.listen ?? "all";
    toolsDir.value = sv.node?.tools_dir ?? "";
  }
});
const foundSvnserve = computed(() => sv.toolPath("svnserve")?.path ?? "");
async function pickToolsDir() {
  const p = await openDialog({ directory: true, title: "选择放着 svnserve、svnadmin、svnlook 的文件夹", defaultPath: toolsDir.value || undefined });
  if (typeof p === "string") toolsDir.value = p;
}
const needsRestart = computed(() => sv.status?.state === "running");
const portOk = computed(() => /^\d+$/.test(port.value) && Number(port.value) > 0 && Number(port.value) < 65536);
async function pickRoot() {
  const p = await openDialog({ directory: true, title: "选择放仓库的文件夹", defaultPath: root.value || undefined });
  if (typeof p === "string") root.value = p;
}
async function saveConf() {
  busy.value = true;
  err.value = "";
  try {
    const patch: { root: string; port: number; listen: "all" | "local"; tools_dir?: string } = { root: root.value.trim(), port: Number(port.value), listen: listen.value };
    if (toolsDir.value.trim() !== (sv.node?.tools_dir ?? "")) patch.tools_dir = toolsDir.value.trim();
    await sv.saveConf(patch);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 自动运行 / 防火墙：只生成，不执行 ----
const auto = ref<ServerAutostart | null>(null);
const fw = ref<ServerFirewall | null>(null);
watch(kind, async (k) => {
  try {
    if (k === "autostart") auto.value = await serverAutostart(sv.nodeId);
    if (k === "firewall") fw.value = await serverFirewall(sv.nodeId);
  } catch (e) {
    err.value = sv.noteErr(e);
  }
});
const saved = ref("");
watch(kind, () => (saved.value = ""));
async function saveAuto() {
  const a = auto.value;
  if (!a) return;
  const windows = a.platform === "windows";
  const text = a.plist_text || a.install_commands.join(windows ? "\r\n" : "\n") + (windows ? "\r\n" : "\n");
  const defaultName = a.plist_text ? (a.plist_path.split(/[\\/]/).pop() ?? "opensvn-svnserve.plist") : windows ? "opensvn-svnserve-install.bat" : "opensvn-svnserve-install.sh";
  try {
    const where = await saveTextFile({ text, defaultName, title: a.plist_text ? "存储启动项配置" : "存储安装命令" });
    if (where) saved.value = where;
  } catch (e) {
    err.value = sv.noteErr(e);
  }
}
function openFw() {
  if (fw.value) window.open(fw.value.settings_url, "_blank");
}
async function recheck() {
  await sv.load();
  close();
}

// ---- 新建仓库 ----
const name = ref("");
const layout = ref(true);
const NAME_RE = /^[A-Za-z0-9._-]+$/;
const nameErr = computed(() => {
  const n = name.value;
  if (!n) return "";
  if (!NAME_RE.test(n)) return "名称只能用字母、数字、短横、下划线和点";
  if (n.startsWith(".")) return "名称不能以点开头";
  if (sv.repos.some((r) => r.name.toLowerCase() === n.toLowerCase())) return `已经有叫 ${n} 的仓库`;
  return "";
});
watch(kind, (k) => {
  if (k === "newRepo") {
    name.value = (sv.dlg as { name?: string }).name ?? "";
    layout.value = true;
  }
});
const repoUrlPreview = computed(() => `${sv.status?.lan_urls[0] ?? sv.status?.local_url ?? "svn://127.0.0.1"}/${name.value || "<名称>"}`);
async function createRepo() {
  if (!name.value || nameErr.value) return;
  busy.value = true;
  err.value = "";
  try {
    const r = await sv.createRepo(name.value, layout.value);
    close();
    await router.push(`/server/${encodeURIComponent(sv.nodeId)}/repo/${encodeURIComponent(r.name)}`);
  } catch (e) {
    const x = toCommandError(e);
    err.value = x.kind === "duplicate_name" ? `已经有叫 ${name.value} 的仓库` : sv.noteErr(x);
  } finally {
    busy.value = false;
  }
}

// ---- 删除仓库 ----
const typed = ref("");
const backupFirst = ref(true);
watch(kind, (k) => {
  if (k === "delRepo" || k === "restore") typed.value = "";
  if (k === "delRepo") backupFirst.value = true;
});
const repo = computed(() => sv.repoInfo);
async function delRepo() {
  if (typed.value !== sv.curRepo || !sv.curRepo) return;
  busy.value = true;
  err.value = "";
  try {
    await sv.deleteRepo(sv.curRepo, typed.value, backupFirst.value);
    close();
    await router.push(`/server/${encodeURIComponent(sv.nodeId)}`);
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}

// ---- 添加路径 ----
const path = ref("");
const pathErr = computed(() => (path.value && !path.value.startsWith("/") ? "路径要以 / 开头，例如 /trunk/src" : ""));
watch(kind, (k) => k === "addPath" && (path.value = ""));
function addPath() {
  if (!path.value || pathErr.value) return;
  sv.addPath(path.value.replace(/\/+$/, "") || "/");
  close();
}

// ---- 备份：恢复 / 失败原因 / 删除 ----
const entry = computed(() => (sv.dlg && "entry" in sv.dlg ? sv.dlg.entry : null));
const gone = computed(() => (entry.value?.revision != null && repo.value?.youngest != null ? repo.value.youngest - entry.value.revision : null));
async function restore() {
  if (!entry.value || typed.value !== entry.value.repo) return;
  await sv.restoreBackup(entry.value, typed.value);
}
async function delBackup() {
  if (!entry.value) return;
  busy.value = true;
  try {
    await sv.deleteBackup(entry.value);
    close();
  } catch (e) {
    err.value = sv.noteErr(e);
  } finally {
    busy.value = false;
  }
}
const when = (t: number | null) => (t ? relativeDateTime(new Date(t * 1000).toISOString()) : "");
</script>

<template>
  <!-- svnserve 设置 -->
  <Dialog :open="kind === 'conf'" title="svnserve 设置" :width="484" :icon="Settings2" @close="close">
    <p class="dlg-desc">{{ needsRestart ? "保存后会重启 svnserve，正在进行的检出和提交会断开。" : "改动在 svnserve 下次启动时生效。" }}</p>
    <div class="sv-form">
      <div class="field">
        <label class="label" for="cf-root">仓库根目录</label>
        <div class="input-row"><input id="cf-root" v-model="root" class="input mono" type="text" spellcheck="false" /><Btn variant="out" size="sm" @click="pickRoot"><FolderOpen class="ic sm" />选择</Btn></div>
        <span class="sv-fh">换目录后，原目录里的仓库不再开放，文件不会动</span>
      </div>
      <div class="field" style="max-width: 180px"><label class="label" for="cf-port">端口</label><input id="cf-port" v-model="port" :class="['input mono', { err: !portOk }]" type="text" inputmode="numeric" /></div>
      <div class="field">
        <span class="label">谁能连接</span>
        <Seg v-model="listen" :options="LISTEN" />
        <span class="sv-fh">{{ listen === "all" ? "监听 0.0.0.0，局域网里的同事能连上来（防火墙放行后）。" : "只监听 127.0.0.1，别的电脑连不上，适合自己试用。" }}改了要重启 svnserve 才生效。</span>
      </div>
      <div class="field">
        <label class="label" for="cf-tools">svnserve、svnadmin 的位置</label>
        <div class="input-row"><input id="cf-tools" v-model="toolsDir" class="input mono" type="text" spellcheck="false" :placeholder="foundSvnserve ? foundSvnserve.replace(/[\\/][^\\/]*$/, '') : '留空按默认位置查找'" /><Btn variant="out" size="sm" @click="pickToolsDir"><FolderOpen class="ic sm" />选择</Btn></div>
        <span class="sv-fh">放着 svnserve、svnadmin、svnlook 的文件夹，会先在这里找。留空就按默认位置（和 svn 同目录、Homebrew、PATH）查找。</span>
      </div>
      <ErrLine v-if="err" :text="err" />
    </div>
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="primary" :loading="busy" :disabled="!portOk || !root.trim()" @click="saveConf">{{ needsRestart ? "保存并重启" : "保存" }}</Btn></template>
  </Dialog>

  <!-- 自动运行 -->
  <Dialog :open="kind === 'autostart'" :title="auto?.platform === 'windows' ? '开机自动运行 svnserve' : '登录后自动运行 svnserve'" :width="540" :icon="Power" @close="close">
    <p class="dlg-desc">{{ auto?.note }}</p>
    <template v-if="auto">
      <template v-if="auto.plist_text">
        <div class="sv-sec">第一步：保存配置文件<span style="flex: 1" /><CopyBtn :text="auto.plist_text" label="复制内容" /></div>
        <pre class="sv-raw" style="max-height: 132px">{{ auto.plist_text }}</pre>
        <div class="muted mono" style="font-size: 11.5px; margin: -2px 0 10px">{{ auto.plist_path }}</div>
      </template>
      <div class="sv-sec">{{ auto.plist_text ? "第二步：在终端里运行" : "在「以管理员身份运行」的终端里执行" }}</div>
      <div v-for="c in auto.install_commands" :key="c" class="sv-cmd"><span class="mono">{{ c }}</span><CopyBtn :text="c" title="复制命令" /></div>
      <div v-if="auto.remove_commands.length" class="note" style="margin-top: 12px"><span>以后不想要了：<span class="mono">{{ auto.remove_commands.join("；") }}</span></span></div>
    </template>
    <ErrLine v-if="err" :text="err" />
    <div v-if="saved" class="note info" style="margin-top: 12px"><Check class="ic" /><span>已存到 <span class="mono">{{ saved }}</span></span></div>
    <template #footer>
      <Btn variant="out" :disabled="!auto" @click="saveAuto"><Download class="ic sm" />存储为…</Btn>
      <Btn variant="out" @click="close">关闭</Btn><Btn variant="primary" @click="recheck"><RefreshCw class="ic sm inv" />我已运行，重新检测</Btn>
    </template>
  </Dialog>

  <!-- 防火墙 -->
  <Dialog :open="kind === 'firewall'" title="让局域网里的电脑能连上" :width="540" :icon="BrickWallFire" split @close="close">
    <p class="dlg-desc">{{ fw?.note }}</p>
    <template v-if="fw">
      <div v-if="fw.install_commands.length" class="sv-sec">在终端里运行（需要管理员权限，OpenSvn 不会替你执行）</div>
      <div v-for="c in fw.install_commands" :key="c" class="sv-cmd"><span class="mono">{{ c }}</span><CopyBtn :text="c" title="复制命令" /></div>
      <div v-if="fw.remove_commands.length" class="sv-sec">以后想撤销</div>
      <div v-for="c in fw.remove_commands" :key="c" class="sv-cmd"><span class="mono">{{ c }}</span><CopyBtn :text="c" title="复制命令" /></div>
    </template>
    <template #footer>
      <Btn v-if="fw?.settings_url" variant="out" @click="openFw"><ExternalLink class="ic sm" />打开防火墙设置</Btn>
      <Btn variant="out" @click="close">关闭</Btn>
      <Btn variant="primary" @click="recheck"><RefreshCw class="ic sm inv" />我已放行，重新检测</Btn>
    </template>
  </Dialog>

  <!-- 新建仓库 -->
  <Dialog :open="kind === 'newRepo'" title="新建仓库" :width="484" :icon="Database" @close="close">
    <p class="dlg-desc">在 {{ sv.node?.root }} 下用 svnadmin create 建一个新仓库{{ sv.isRemote ? `，在 ${sv.node?.host} 上执行` : "" }}。</p>
    <div class="sv-form">
      <div class="field">
        <label class="label" for="nr-name">名称</label>
        <input id="nr-name" v-model="name" :class="['input mono', { err: !!nameErr }]" type="text" spellcheck="false" autocapitalize="off" placeholder="coupon-rules" data-autofocus @keydown.enter.prevent="createRepo" />
        <span v-if="nameErr" class="sv-fe"><CircleAlert />{{ nameErr }}</span>
        <span v-else class="sv-fh mono">{{ repoUrlPreview }}</span>
      </div>
      <button type="button" class="ckl" @click="layout = !layout"><span :class="['cb', { on: layout }]"><Check class="ic" /></span><span>一并建好 trunk、branches、tags<span class="muted" style="display: block">用一次提交建好三个目录，作为 r1</span></span></button>
    </div>
    <div class="sv-cmd"><span class="mono ell" style="flex: 1">svnadmin create {{ sv.node?.root }}{{ sep }}{{ name || "<名称>" }}</span></div>
    <ErrLine v-if="err" :text="err" style="margin-top: 8px" />
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="primary" :loading="busy" :disabled="!name || !!nameErr" @click="createRepo">{{ busy ? "正在创建…" : "创建仓库" }}</Btn></template>
  </Dialog>

  <!-- 添加路径 -->
  <Dialog :open="kind === 'addPath'" title="给哪个路径加规则" :width="440" :icon="Folder" @close="close">
    <div class="sv-form">
      <div v-if="sv.curRepo" class="field">
        <span class="label">从仓库里选</span>
        <PathTree :node="sv.nodeId" :repo="sv.curRepo" :model-value="path" @update:model-value="(p: string) => (path = p)" />
      </div>
      <div class="field">
        <label class="label" for="ap-path">仓库里的路径</label>
        <input id="ap-path" v-model="path" :class="['input mono', { err: !!pathErr }]" type="text" spellcheck="false" placeholder="/trunk/src" data-autofocus @keydown.enter.prevent="addPath" />
        <span v-if="pathErr" class="sv-fe"><CircleAlert />{{ pathErr }}</span>
        <span v-else class="sv-fh">点上面的目录，或者直接输入（还不存在的路径也可以）。加进表格后，给每个组设值才会真正写进 authz。</span>
      </div>
    </div>
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="primary" :disabled="!path || !!pathErr" @click="addPath"><Plus class="ic sm inv" />添加路径</Btn></template>
  </Dialog>

  <!-- 删除仓库 -->
  <Dialog :open="kind === 'delRepo'" :title="`删除仓库 ${sv.curRepo}？`" :width="520" :icon="Trash2" danger @close="close">
    <p class="dlg-desc">{{ sv.isRemote ? "远程服务器上没有废纸篓，删除后只能从备份恢复。" : `仓库目录会移到${trash}。` }}</p>
    <div class="impact">
      <b>删除后</b>
      <ul>
        <li v-if="repo?.youngest != null">仓库里的全部 {{ repo.youngest }} 个版本都不在了</li>
        <li>svnserve 不再提供 <span class="mono">{{ sv.repoUrls?.lan[0] ?? sv.repoUrls?.local }}</span></li>
        <li>已经检出的工作副本不能再提交和更新</li>
      </ul>
    </div>
    <button type="button" class="ckl" style="margin: 2px 0 12px" @click="backupFirst = !backupFirst"><span :class="['cb', { on: backupFirst }]"><Check class="ic" /></span><span>删除前先备份到 <span class="mono">{{ sv.node?.backup_dir }}</span><span class="muted" style="display: block">{{ repo ? `约 ${formatBytes(repo.size_bytes)}` : "" }}</span></span></button>
    <div class="field">
      <label class="label" for="dr-typed">输入仓库名 <b class="mono" style="color: var(--c-conf)">{{ sv.curRepo }}</b> 确认</label>
      <input id="dr-typed" v-model="typed" :class="['input mono', { 'ok-b': typed === sv.curRepo }]" type="text" spellcheck="false" :placeholder="sv.curRepo ?? ''" @keydown.enter.prevent />
    </div>
    <ErrLine v-if="err" :text="err" style="margin-top: 8px" />
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="red" :loading="busy" :disabled="typed !== sv.curRepo" @click="delRepo">删除仓库</Btn></template>
  </Dialog>

  <!-- 从备份恢复 -->
  <Dialog :open="kind === 'restore'" :title="`从备份恢复 ${entry?.repo}？`" :width="520" :icon="ArchiveRestore" danger @close="close">
    <p class="dlg-desc">仓库会回到 {{ when(entry?.time ?? null) }} 的样子{{ entry?.revision != null ? `（r${entry.revision}）` : "" }}。</p>
    <div class="impact">
      <b>{{ gone != null && gone > 0 ? `之后的 ${gone} 个版本会从服务器上消失` : "仓库会整个换回备份时的样子" }}</b>
      <ul>
        <li v-if="gone != null && gone > 0">r{{ (entry?.revision ?? 0) + 1 }} 至 r{{ repo?.youngest }} 的提交不再存在</li>
        <li>已经检出的工作副本会和服务器对不上，要重新检出</li>
        <li>passwd、authz 和钩子也一起回到备份时的样子</li>
        <li>恢复期间这个仓库暂时不能访问，大约 1 分钟</li>
      </ul>
    </div>
    <div class="note info"><span v-if="sv.isRemote">恢复前，现在的仓库会整个存进备份目录，列表里标为「恢复前」，恢复错了还能换回来。服务器上的 svnserve 还在运行时不能恢复，OpenSvn 不会替你停它。</span><span v-else>恢复前先把现在的仓库完整备份一份，恢复错了还能换回来。恢复需要先停掉不是 OpenSvn 启动的 svnserve。</span></div>
    <div class="field">
      <label class="label" for="rs-typed">输入仓库名 <b class="mono" style="color: var(--c-conf)">{{ entry?.repo }}</b> 确认</label>
      <input id="rs-typed" v-model="typed" :class="['input mono', { 'ok-b': typed === entry?.repo }]" type="text" spellcheck="false" :placeholder="entry?.repo ?? ''" @keydown.enter.prevent />
    </div>
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="red" :disabled="typed !== entry?.repo" @click="restore">{{ entry?.revision != null ? `恢复到 r${entry.revision}` : "恢复" }}</Btn></template>
  </Dialog>

  <!-- 备份没有完成 -->
  <Dialog :open="kind === 'bakWhy'" title="备份没有完成" :width="520" :icon="CircleAlert" danger @close="close">
    <p class="dlg-desc">已经复制的部分没有留下，仓库本身没有变化。</p>
    <pre class="sv-raw">{{ entry?.error }}</pre>
    <template #footer><Btn variant="out" @click="close">关闭</Btn><Btn variant="primary" @click="close(); sv.backupNow()">重试</Btn></template>
  </Dialog>

  <!-- 删除一份备份 -->
  <Dialog :open="kind === 'bakDelete'" title="删除这份备份？" :width="440" :icon="Trash2" danger @close="close">
    <p class="dlg-desc">{{ entry?.repo }} 的 {{ when(entry?.time ?? null) }} 这一份备份会被删除，不能撤销。</p>
    <ErrLine v-if="err" :text="err" />
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="red" :loading="busy" @click="delBackup">删除备份</Btn></template>
  </Dialog>

  <!-- 卸载钩子 -->
  <Dialog :open="kind === 'hookUninstall'" title="卸载「只允许管理员合并」？" :width="440" :icon="ShieldX" danger @close="close">
    <p class="dlg-desc">卸载后，普通账号又能把分支合并到受保护的目录（除非权限规则拦着）。</p>
    <div class="flist">
      <div class="fr"><Undo2 class="ic" /><span><span class="mono">pre-commit</span> 恢复为安装前的内容</span></div>
      <div class="fr"><Trash2 class="ic" /><span>删除合并检查脚本、配置和 <span class="mono">pre-commit.local</span></span></div>
    </div>
    <ErrLine v-if="sv.hookError" :text="sv.hookError" />
    <template #footer><Btn variant="out" @click="close">取消</Btn><Btn variant="red" :loading="sv.hookBusy === 'uninstall'" @click="sv.uninstallHook()">卸载</Btn></template>
  </Dialog>
</template>
