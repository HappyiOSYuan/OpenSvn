<script setup lang="ts">
import { CircleAlert, Download, FolderOpen, RefreshCw, Terminal, TriangleAlert, CircleCheck, Copy, Check } from "lucide-vue-next";
import { openDialog as open } from "../api/bridge";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { useRouter } from "vue-router";
import appIcon from "../assets/app-icon.png";
import { svnSetCustomPath, toCommandError } from "../api/svn";
import Btn from "../components/ui/Btn.vue";
import CodeBlock from "../components/ui/CodeBlock.vue";
import Seg from "../components/ui/Seg.vue";
import { proceed } from "../boot";
import { useSvnStore } from "../stores/svn";
import { copyText } from "../utils/clipboard";

const svn = useSvnStore();
const router = useRouter();

const BREW_INSTALL = "brew install subversion";
const BREW_SCRIPT = '/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"';

type Screen = "checking" | "brew" | "installing" | "failed" | "nobrew" | "linux" | "too_old" | "windows" | "manual";

const screen = computed<Screen>(() => {
  if (svn.detecting) return "checking";
  if (svn.installPhase === "running") return "installing";
  if (svn.installPhase === "failed") return "failed";
  const d = svn.detection;
  if (!d) return "manual";
  if (d.kind === "too_old") return "too_old";
  if (d.kind === "not_found") {
    if (d.os === "windows") return "windows";
    if (d.os === "macos") return d.has_brew ? "brew" : "nobrew";
    return "linux";
  }
  return "checking";
});

const notFound = computed(() => (svn.detection?.kind === "not_found" ? svn.detection : null));
const tooOld = computed(() => (svn.detection?.kind === "too_old" ? svn.detection : null));
const isMac = /Mac/i.test(navigator.platform) || /Mac OS/i.test(navigator.userAgent);
const upgradeCommand = computed(() =>
  isMac ? BREW_INSTALL : (notFound.value?.install_hint.command ?? "sudo apt install subversion"),
);

// Linux distro switcher
const DISTROS = [
  { value: "debian", label: "Ubuntu / Debian", cmd: "sudo apt install subversion" },
  { value: "fedora", label: "Fedora", cmd: "sudo dnf install subversion" },
  { value: "arch", label: "Arch", cmd: "sudo pacman -S subversion" },
] as const;
type DistroKey = (typeof DISTROS)[number]["value"];
function distroKey(id: string | null | undefined): DistroKey {
  const s = (id ?? "").toLowerCase();
  if (/fedora|rhel|centos|rocky|alma/.test(s)) return "fedora";
  if (/arch|manjaro|endeavour/.test(s)) return "arch";
  return "debian";
}
const distro = ref<DistroKey>(distroKey(notFound.value?.linux_distro));
watch(notFound, (n) => (distro.value = distroKey(n?.linux_distro)));
const distroCmd = computed(() => DISTROS.find((d) => d.value === distro.value)!.cmd);
const distroName = computed(() => {
  const id = notFound.value?.linux_distro;
  return id ? id.charAt(0).toUpperCase() + id.slice(1) : "";
});

const pathError = ref("");
const busy = ref(false);

async function redetect() {
  pathError.value = "";
  svn.resetInstall();
  await svn.detect();
  await proceed(router);
}

function openDownload() {
  window.open(notFound.value?.install_hint.url ?? "https://sliksvn.com/download/", "_blank");
}

async function pickPath() {
  pathError.value = "";
  const picked = await open({ multiple: false, directory: false, title: "选择 svn 可执行文件" });
  if (typeof picked !== "string") return;
  try {
    svn.apply(await svnSetCustomPath(picked));
    await proceed(router);
  } catch (e) {
    pathError.value = toCommandError(e).message;
  }
}

async function install() {
  pathError.value = "";
  busy.value = true;
  const code = await svn.startInstall();
  busy.value = false;
  if (code === 0) await redetect();
}

// install log auto-scroll
const logEl = ref<HTMLElement | null>(null);
watch(
  () => svn.installLog.length,
  async () => {
    await nextTick();
    if (logEl.value) logEl.value.scrollTop = logEl.value.scrollHeight;
  },
);
watch(screen, async (s) => {
  if (s === "installing" || s === "failed") {
    await nextTick();
    if (logEl.value) logEl.value.scrollTop = logEl.value.scrollHeight;
  }
});

const copied = ref(false);
let copyTimer = 0;
async function copyLog() {
  await copyText(svn.installLog.map((l) => l.line).join("\n"));
  copied.value = true;
  window.clearTimeout(copyTimer);
  copyTimer = window.setTimeout(() => (copied.value = false), 1500);
}
onBeforeUnmount(() => window.clearTimeout(copyTimer));

function isErrLine(i: number, stream: string) {
  return stream === "stderr" && svn.installPhase === "failed" && i >= svn.installLog.length - 4;
}
</script>

<template>
  <div class="wiz-shell">
    <Transition name="card">
      <!-- 检测中 -->
      <div v-if="screen === 'checking'" key="checking" class="wiz-card compact">
        <div class="wiz-body">
          <div class="wiz-head center">
            <img class="wiz-logo app-icon-img" :src="appIcon" alt="" />
            <div>
              <div class="wiz-title">正在检测 svn 环境</div>
              <div class="wiz-desc">正在查找本机已安装的 svn 可执行文件并验证版本。</div>
            </div>
          </div>
          <div class="progress-wrap">
            <div class="progress-track"><div class="progress-bar indet" /></div>
            <div class="progress-meta">
              <span class="progress-status"><RefreshCw class="ic sm tint-blue spin" />正在检查系统常用位置与命令行路径…</span>
            </div>
          </div>
        </div>
      </div>

      <!-- macOS 已装 Homebrew -->
      <div v-else-if="screen === 'brew'" key="brew" class="wiz-card">
        <div class="wiz-body">
          <div class="wiz-head">
            <img class="wiz-logo app-icon-img" :src="appIcon" alt="" />
            <div>
              <div class="wiz-title">未找到 svn</div>
              <div class="wiz-desc">OpenSvn 需要本机安装 1.8 及以上版本的 svn 命令行工具。</div>
            </div>
          </div>
          <div class="panel-box">
            <div class="panel-title"><CircleCheck class="ic sm tint-green" />已检测到 Homebrew，可直接安装</div>
            <div class="cmd-box">
              <span class="cmd-prefix"><Terminal class="ic sm" /><span class="cmd-code">{{ BREW_INSTALL }}</span></span>
            </div>
            <div class="panel-note">点击下方按钮将在应用内执行上述命令并显示安装日志，不需要管理员密码。</div>
            <div><Btn variant="primary" size="lg" :loading="busy" @click="install"><Download class="ic inv" />一键安装</Btn></div>
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot">
          <Btn @click="pickPath"><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <Btn @click="redetect"><RefreshCw class="ic sm" />重新检测</Btn>
        </div>
      </div>

      <!-- 安装中 -->
      <div v-else-if="screen === 'installing'" key="installing" class="wiz-card wide">
        <div class="wiz-body">
          <div class="wiz-head">
            <img class="wiz-logo app-icon-img" :src="appIcon" alt="" />
            <div>
              <div class="wiz-title">正在安装 svn</div>
              <div class="wiz-desc">正在执行 brew install subversion，安装完成后将自动重新检测。</div>
            </div>
          </div>
          <div class="progress-wrap">
            <div class="progress-meta">
              <span class="progress-status"><RefreshCw class="ic sm tint-blue spin" />正在安装 subversion…</span>
              <span class="muted">请勿关闭窗口</span>
            </div>
            <div class="progress-track"><div class="progress-bar indet" /></div>
          </div>
          <div ref="logEl" class="log-box">
            <div v-for="(l, i) in svn.installLog" :key="i" :class="['log-line', { cmd: l.line.startsWith('$') || i === svn.installLog.length - 1 }]">{{ l.line }}</div>
          </div>
        </div>
        <div class="wiz-foot">
          <Btn disabled><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <div class="btn-row">
            <Btn disabled><RefreshCw class="ic sm" />重新检测</Btn>
            <Btn variant="primary" disabled><Download class="ic sm" />正在安装…</Btn>
          </div>
        </div>
      </div>

      <!-- 安装失败 -->
      <div v-else-if="screen === 'failed'" key="failed" class="wiz-card wide">
        <div class="wiz-body">
          <div class="wiz-head">
            <div class="status-badge red"><CircleAlert class="ic tint-red" /></div>
            <div>
              <div class="wiz-title">安装失败</div>
              <div class="wiz-desc">执行 brew install subversion 时发生错误，请查看日志后重试或检查网络连接。</div>
            </div>
          </div>
          <div ref="logEl" class="log-box">
            <template v-for="(l, i) in svn.installLog" :key="i">
              <div v-if="i > 0" :class="['log-line', { err: isErrLine(i, l.stream) }]">{{ l.line }}</div>
            </template>
          </div>
        </div>
        <div class="wiz-foot">
          <Btn @click="copyLog"><Check v-if="copied" class="ic sm" /><Copy v-else class="ic sm" />{{ copied ? "已复制" : "复制日志" }}</Btn>
          <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
        </div>
      </div>

      <!-- macOS 未装 Homebrew -->
      <div v-else-if="screen === 'nobrew'" key="nobrew" class="wiz-card wide">
        <div class="wiz-body">
          <div class="wiz-head">
            <img class="wiz-logo app-icon-img" :src="appIcon" alt="" />
            <div>
              <div class="wiz-title">未找到 svn</div>
              <div class="wiz-desc">本机未找到 svn，也未检测到 Homebrew。请选择以下方式完成配置。</div>
            </div>
          </div>
          <div class="panel-box">
            <div class="panel-title"><Terminal class="ic sm" />在终端安装 Homebrew 与 svn</div>
            <div class="panel-note">安装 Homebrew 需要管理员密码，应用不代为执行。请复制以下命令到终端运行，完成后返回重新检测。</div>
            <CodeBlock :code="BREW_SCRIPT" wrap />
            <CodeBlock :code="BREW_INSTALL" />
          </div>
          <div class="panel-box">
            <div class="panel-row">
              <div>
                <div class="panel-title">手动指定 svn 路径</div>
                <div class="panel-note">如果已通过其他方式安装了 svn，可直接选择可执行文件。</div>
              </div>
              <Btn @click="pickPath"><FolderOpen class="ic sm" />选择路径</Btn>
            </div>
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot end">
          <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
        </div>
      </div>

      <!-- Linux -->
      <div v-else-if="screen === 'linux'" key="linux" class="wiz-card">
        <div class="wiz-body">
          <div class="wiz-head">
            <img class="wiz-logo app-icon-img" :src="appIcon" alt="" />
            <div>
              <div class="wiz-title">未找到 svn</div>
              <div class="wiz-desc">
                {{ distroName ? `已识别当前系统为 ${distroName}。` : "" }}安装需要管理员权限，请复制对应命令到终端执行。
              </div>
            </div>
          </div>
          <div class="panel-box">
            <div class="panel-row">
              <span class="panel-title">选择发行版</span>
              <Seg v-model="distro" :options="DISTROS.map((d) => ({ value: d.value, label: d.label }))" />
            </div>
            <CodeBlock :code="distroCmd" prompt />
            <div class="panel-note">在终端安装完成后，点击下方「重新检测」即可继续。</div>
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot">
          <Btn @click="pickPath"><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
        </div>
      </div>

      <!-- 版本过低 -->
      <div v-else-if="screen === 'too_old'" key="too_old" class="wiz-card">
        <div class="wiz-body">
          <div class="wiz-head">
            <div class="status-badge amber"><TriangleAlert class="ic tint-amber" /></div>
            <div>
              <div class="wiz-title">svn 版本过低</div>
              <div class="wiz-desc">OpenSvn 要求 svn 1.8 及以上版本，当前找到的版本不兼容，请升级后重试。</div>
            </div>
          </div>
          <div class="kv-box">
            <div class="kv-row"><span class="kv-k">当前路径</span><span class="kv-v mono">{{ tooOld?.path }}</span></div>
            <div class="kv-row"><span class="kv-k">当前版本</span><span class="kv-v"><span class="mono">{{ tooOld?.version }}</span><span class="pill amber">要求 ≥ 1.8</span></span></div>
          </div>
          <div class="panel-box">
            <div class="panel-title"><Terminal class="ic sm" />升级方法</div>
            <div class="panel-note">在终端运行以下命令安装新版 svn，完成后点击「重新检测」。</div>
            <CodeBlock :code="upgradeCommand" />
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot">
          <Btn @click="pickPath"><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
        </div>
      </div>

      <!-- Windows：未找到 svn -->
      <div v-else-if="screen === 'windows'" key="windows" class="wiz-card">
        <div class="wiz-body">
          <div class="wiz-head">
            <div class="status-badge red"><CircleAlert class="ic tint-red" /></div>
            <div>
              <div class="wiz-title">未找到 svn 命令行工具</div>
              <div class="wiz-desc">OpenSvn 需要 svn 1.8 及以上的命令行工具（svn.exe）。任意来源的都可以。</div>
            </div>
          </div>
          <div class="panel-box">
            <div class="panel-title">推荐：安装 SlikSVN</div>
            <div class="panel-note">免费的纯命令行版，只有几 MB，不会往资源管理器里加右键菜单。按默认位置安装后，回来点「重新检测」。</div>
          </div>
          <div class="panel-box">
            <div class="panel-title">其他方式</div>
            <div class="panel-note">已经装了 TortoiseSVN：重新运行它的安装程序，勾选「command line client tools」。也可以用 VisualSVN、Scoop、Chocolatey 等安装的 svn：只要 svn 在 PATH 里就能自动找到，否则点「手动指定 svn 路径」选择 svn.exe。</div>
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot">
          <Btn @click="pickPath"><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <span style="display: flex; gap: 8px">
            <Btn @click="openDownload"><Download class="ic sm" />打开 SlikSVN 下载页</Btn>
            <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
          </span>
        </div>
      </div>

      <!-- 检测本身失败 -->
      <div v-else key="manual" class="wiz-card">
        <div class="wiz-body">
          <div class="wiz-head">
            <div class="status-badge red"><CircleAlert class="ic tint-red" /></div>
            <div>
              <div class="wiz-title">无法检测 svn</div>
              <div class="wiz-desc">{{ svn.error || "检测 svn 环境时出错，请重试，或手动指定 svn 路径。" }}</div>
            </div>
          </div>
          <div v-if="pathError" class="wiz-err"><CircleAlert class="ic sm tint-red" />{{ pathError }}</div>
        </div>
        <div class="wiz-foot">
          <Btn @click="pickPath"><FolderOpen class="ic sm" />手动指定 svn 路径</Btn>
          <Btn variant="primary" @click="redetect"><RefreshCw class="ic inv" />重新检测</Btn>
        </div>
      </div>
    </Transition>
  </div>
</template>
