<script setup lang="ts">
import { T } from "../i18n/T";
import { t } from "../i18n";
import {
  Check, CircleAlert, CircleCheck, Copy, Download, ExternalLink, FolderOpen, LoaderCircle, RefreshCw, RotateCcw, Terminal, TriangleAlert, X,
} from "lucide-vue-next";
import { openDialog as open } from "../api/bridge";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { svnSetCustomPath, toCommandError } from "../api/svn";
import Btn from "../components/ui/Btn.vue";
import Seg from "../components/ui/Seg.vue";
import { proceed } from "../boot";
import { useSvnStore } from "../stores/svn";
import { copyText } from "../utils/clipboard";
import "../styles/setup.css";

const svn = useSvnStore();
const router = useRouter();

const BREW_INSTALL = "brew install subversion";
const BREW_SCRIPT = '/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"';

type Screen = "checking" | "brew" | "installing" | "failed" | "nobrew" | "linux" | "too_old" | "windows" | "manual" | "manualBad" | "done";

/** 用户做了一次操作（安装、重新检测、手动指定）之后找到了 svn：先显示「svn 已就绪」，点「开始使用」再进工作区。 */
const ready = ref(false);
/** 手动指定的文件不是可用的 svn：路径和 svn 给出的输出原文。 */
const bad = ref<{ path: string; out: string } | null>(null);
/** 在 Windows 上重新检测过一次仍没找到。 */
const rechecked = ref(false);

const screen = computed<Screen>(() => {
  if (svn.detecting) return "checking";
  if (svn.installPhase === "running") return "installing";
  if (svn.installPhase === "failed") return "failed";
  if (bad.value) return "manualBad";
  const d = svn.detection;
  if (!d) return "manual";
  if (ready.value && d.kind === "found") return "done";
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
const found = computed(() => (svn.detection?.kind === "found" ? svn.detection : null));
const isMac = /Mac/i.test(navigator.platform) || /Mac OS/i.test(navigator.userAgent);
const isWin = /Win/i.test(navigator.platform);
const upgradeCommand = computed(() => (isMac ? BREW_INSTALL : (notFound.value?.install_hint.command ?? "sudo apt install subversion")));

/** 步骤条：0 检测 svn / 1 安装或指定 / 3 全部完成 */
const steps = computed(() => [t("检测 svn"), t("安装或指定"), t("完成")]);
const stepAt = computed(() => (screen.value === "checking" ? 0 : screen.value === "done" ? 3 : 1));

// ---- 检测位置（逐行点亮，只是界面节奏；检测本身由后端一次完成） ----
const SCAN_WIN = () => [
  t("PATH 环境变量"),
  "C:\\Program Files\\SlikSvn\\bin\\svn.exe",
  "C:\\Program Files\\TortoiseSVN\\bin\\svn.exe",
  "C:\\Program Files (x86)\\Subversion\\bin\\svn.exe",
];
const SCAN_MAC = () => [t("PATH 环境变量"), "/opt/homebrew/bin/svn", "/usr/local/bin/svn", "/usr/bin/svn"];
const SCAN_LINUX = () => [t("PATH 环境变量"), "/usr/local/bin/svn", "/usr/bin/svn"];
const scanPaths = computed(() => (isWin ? SCAN_WIN() : isMac ? SCAN_MAC() : SCAN_LINUX()));
const scanAt = ref(0);
let scanTimer = 0;
watch(
  screen,
  (s) => {
    window.clearInterval(scanTimer);
    scanAt.value = 0;
    if (s !== "checking") return;
    scanTimer = window.setInterval(() => {
      if (scanAt.value < scanPaths.value.length - 1) scanAt.value++;
    }, 420);
  },
  { immediate: true },
);

// ---- Linux 发行版 ----
const DISTROS = [
  { value: "debian", label: "Debian / Ubuntu", cmd: "sudo apt install subversion" },
  { value: "fedora", label: "Fedora / RHEL", cmd: "sudo dnf install subversion" },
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

const busy = ref(false);

async function redetect() {
  bad.value = null;
  ready.value = false;
  svn.resetInstall();
  await svn.detect();
  if (svn.detection?.kind === "found") ready.value = true;
  else if (svn.detection?.kind === "not_found" && svn.detection.os === "windows") rechecked.value = true;
}

async function start() {
  await proceed(router);
}

function openDownload() {
  window.open(notFound.value?.install_hint.url ?? "https://sliksvn.com/download/", "_blank");
}

async function pickPath() {
  const picked = await open({ multiple: false, directory: false, title: t("选择 svn 可执行文件") });
  if (typeof picked !== "string") return;
  try {
    svn.apply(await svnSetCustomPath(picked));
    bad.value = null;
    ready.value = true;
  } catch (e) {
    bad.value = { path: picked, out: toCommandError(e).message };
  }
}

async function install() {
  bad.value = null;
  busy.value = true;
  const code = await svn.startInstall();
  busy.value = false;
  if (code === 0) await redetect();
}

// ---- 安装日志 ----
const logEl = ref<HTMLElement | null>(null);
async function toBottom() {
  await nextTick();
  if (logEl.value) logEl.value.scrollTop = logEl.value.scrollHeight;
}
watch(() => svn.installLog.length, toBottom);
watch(screen, (s) => {
  if (s === "installing" || s === "failed") void toBottom();
});

/** 依赖进度：brew 先打印「Installing dependencies for subversion: a, b, c」，每个依赖倒出（Pouring）一次。读不到就用不定进度。 */
const deps = computed(() => {
  const lines = svn.installLog.map((l) => l.line);
  const head = lines.find((l) => /^==> Installing dependencies for subversion:/.test(l));
  if (!head) return null;
  const total = head.split(":")[1]?.split(",").filter((x) => x.trim()).length ?? 0;
  if (!total) return null;
  const done = lines.filter((l) => /^==> Pouring (?!subversion--)/.test(l)).length;
  return { total, done: Math.min(done, total) };
});

function logClass(line: string) {
  if (/^Error/i.test(line)) return "e";
  if (/^==>/.test(line) || line.startsWith("$")) return "h";
  return "";
}

const copiedKey = ref("");
let copyTimer = 0;
async function copy(key: string, text: string) {
  await copyText(text);
  copiedKey.value = key;
  window.clearTimeout(copyTimer);
  copyTimer = window.setTimeout(() => (copiedKey.value = ""), 1500);
}
const logText = () => svn.installLog.map((l) => l.line).join("\n");
onBeforeUnmount(() => {
  window.clearTimeout(copyTimer);
  window.clearInterval(scanTimer);
});
</script>

<template>
  <div class="su-wrap">
    <div :key="screen + (rechecked && screen === 'windows' ? 'again' : '')" class="su">
      <div class="su-steps" :aria-label="t('进度')">
        <template v-for="(label, i) in steps" :key="label">
          <b v-if="i > 0" />
          <span :class="{ done: i < stepAt, on: i === stepAt }">
            <i><Check v-if="i < stepAt" />
              <template v-else>{{ i + 1 }}</template></i>{{ label }}
          </span>
        </template>
      </div>

      <!-- 检测中 -->
      <template v-if="screen === 'checking'">
        <div class="su-ic"><LoaderCircle class="spin" /></div>
        <h1>{{ t("正在检测 svn 环境") }}</h1>
        <p class="su-p">{{ t("OpenSvn 调用你电脑上的 svn 命令行工具完成所有操作，先找一下它在哪里。") }}</p>
        <div class="su-scan">
          <div v-for="(p, i) in scanPaths" :key="p" :class="['su-sc', { run: i === scanAt, wait: i > scanAt }]">
            <span class="su-sc-i"><X v-if="i < scanAt" /><LoaderCircle v-else-if="i === scanAt" class="spin" /></span>
            <span class="mono">{{ p }}</span>
            <span class="su-sc-r">{{ i < scanAt ? t('没有', { ctx: 'scan' }) : i === scanAt ? t('检查中') : "" }}</span>
          </div>
        </div>
      </template>

      <!-- macOS 已装 Homebrew -->
      <template v-else-if="screen === 'brew'">
        <div class="su-ic warn"><Terminal /></div>
        <h1>{{ t("未找到 svn") }}</h1>
        <p class="su-p">{{ t("已检测到 Homebrew，可直接安装。安装在你自己的 Homebrew 目录里，不需要管理员密码。") }}</p>
        <div class="su-card">
          <div class="su-cmd">
            <span class="mono">{{ BREW_INSTALL }}</span>
            <Btn size="xs" @click="copy('brew', BREW_INSTALL)"><Check v-if="copiedKey === 'brew'" class="ic sm" /><Copy v-else class="ic sm" />{{ copiedKey === "brew" ? t('已复制') : t('复制') }}</Btn>
          </div>
          <div class="su-note">{{ t("在 OpenSvn 里运行，安装过程的输出会显示在下面。大约需要 1 到 3 分钟。") }}</div>
        </div>
        <div class="su-acts">
          <Btn variant="primary" size="big" :loading="busy" @click="install"><Download v-if="!busy" class="ic inv" />{{ t("一键安装") }}</Btn>
          <Btn variant="out" size="big" @click="redetect"><RefreshCw class="ic" />{{ t("重新检测") }}</Btn>
        </div>
        <div class="su-alt"><Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn></div>
      </template>

      <!-- 安装中 -->
      <template v-else-if="screen === 'installing'">
        <div class="su-ic"><Download /></div>
        <h1>{{ t("正在安装 svn") }}</h1>
        <p class="su-p">{{ t("正在通过 Homebrew 安装 subversion 及其依赖。可以离开这个页面，安装会在后台继续。") }}</p>
        <div class="su-prog">
          <div class="su-prog-l"><i v-if="deps" :style="{ width: `${(deps.done / deps.total) * 100}%` }" /><i v-else class="indet" /></div>
          <span v-if="deps" class="mono">{{ t("{done} / {total} 个依赖", { done: deps.done, total: deps.total }) }}</span>
        </div>
        <div ref="logEl" class="su-log">
          <div v-for="(l, i) in svn.installLog" :key="i" :class="logClass(l.line)">{{ l.line }}</div>
          <div><span class="caret" /></div>
        </div>
        <div class="su-acts"><Btn variant="out" size="big" loading>{{ t("安装中…") }}</Btn></div>
      </template>

      <!-- 安装失败 -->
      <template v-else-if="screen === 'failed'">
        <div class="su-ic red"><CircleAlert /></div>
        <h1>{{ t("安装失败") }}</h1>
        <p class="su-p"><T k="Homebrew 没能完成安装，下面是它的输出。常见原因是 Homebrew 目录的权限被改过，在终端里运行 {cmd} 可以看到具体建议。"><template #cmd><span class="mono">brew doctor</span></template></T></p>
        <div ref="logEl" class="su-log">
          <template v-for="(l, i) in svn.installLog" :key="i">
            <div v-if="i > 0" :class="logClass(l.line) || (l.stream === 'stderr' ? 'e' : '')">{{ l.line }}</div>
          </template>
        </div>
        <div class="su-acts">
          <Btn variant="primary" size="big" @click="install"><RotateCcw class="ic inv" />{{ t("重试") }}</Btn>
          <Btn variant="out" size="big" @click="copy('log', logText())"><Check v-if="copiedKey === 'log'" class="ic" /><Copy v-else class="ic" />{{ copiedKey === "log" ? t('已复制') : t('复制日志') }}</Btn>
        </div>
        <div class="su-alt"><Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn></div>
      </template>

      <!-- macOS 未装 Homebrew -->
      <template v-else-if="screen === 'nobrew'">
        <div class="su-ic warn"><Terminal /></div>
        <h1>{{ t("未找到 svn") }}</h1>
        <p class="su-p">{{ t("这台 Mac 上没有 svn，也没有 Homebrew。选一种方式安装，装好后点「重新检测」。") }}</p>
        <div class="su-opts">
          <div class="su-card">
            <div class="su-oh"><b>{{ t("先装 Homebrew，再装 svn") }}</b><span class="su-tag">{{ t("推荐") }}</span></div>
            <p>{{ t("在「终端」里依次运行这两条命令，第一条会要求输入这台电脑的登录密码。") }}</p>
            <div class="su-cmd">
              <span class="mono">{{ BREW_SCRIPT }}</span>
              <Btn size="xs" icon :aria-label="t('复制命令')" @click="copy('script', BREW_SCRIPT)"><Check v-if="copiedKey === 'script'" /><Copy v-else /></Btn>
            </div>
            <div class="su-cmd">
              <span class="mono">{{ BREW_INSTALL }}</span>
              <Btn size="xs" icon :aria-label="t('复制命令')" @click="copy('brew', BREW_INSTALL)"><Check v-if="copiedKey === 'brew'" /><Copy v-else /></Btn>
            </div>
          </div>
          <div class="su-card">
            <div class="su-oh"><b>{{ t("已经装过 svn") }}</b></div>
            <p>{{ t("比如用 MacPorts 装的，或者公司统一分发的版本。直接告诉 OpenSvn 它在哪里。") }}</p>
            <Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn>
          </div>
        </div>
        <div class="su-acts"><Btn variant="primary" size="big" @click="redetect"><RefreshCw class="ic inv" />{{ t("重新检测") }}</Btn></div>
      </template>

      <!-- Linux -->
      <template v-else-if="screen === 'linux'">
        <div class="su-ic warn"><Terminal /></div>
        <h1>{{ t("未找到 svn") }}</h1>
        <p class="su-p">{{ t("用系统的包管理器安装，需要管理员密码，请在终端里运行。") }}</p>
        <div class="su-card">
          <Seg v-model="distro" :options="DISTROS.map((d) => ({ value: d.value, label: d.label }))" />
          <div class="su-cmd" style="margin-top: 12px">
            <span class="mono">{{ distroCmd }}</span>
            <Btn size="xs" @click="copy('distro', distroCmd)"><Check v-if="copiedKey === 'distro'" class="ic sm" /><Copy v-else class="ic sm" />{{ copiedKey === "distro" ? t('已复制') : t('复制') }}</Btn>
          </div>
        </div>
        <div class="su-acts"><Btn variant="primary" size="big" @click="redetect"><RefreshCw class="ic inv" />{{ t("重新检测") }}</Btn></div>
        <div class="su-alt"><Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn></div>
      </template>

      <!-- 版本过低 -->
      <template v-else-if="screen === 'too_old'">
        <div class="su-ic warn"><TriangleAlert /></div>
        <h1>{{ t("svn 版本过低") }}</h1>
        <p class="su-p"><T k="找到的是 {path}，版本 {version}。OpenSvn 要求 1.8 或更高，旧版本不支持部分 XML 输出。"><template #path><span class="mono">{{ tooOld?.path }}</span></template><template #version><span class="mono">{{ tooOld?.version }}</span></template></T></p>
        <div class="su-card">
          <div class="su-cmd">
            <span class="mono">{{ upgradeCommand }}</span>
            <Btn size="xs" @click="copy('up', upgradeCommand)"><Check v-if="copiedKey === 'up'" class="ic sm" /><Copy v-else class="ic sm" />{{ copiedKey === "up" ? t('已复制') : t('复制') }}</Btn>
          </div>
        </div>
        <div class="su-acts">
          <Btn v-if="isMac" variant="primary" size="big" :loading="busy" @click="install"><Download v-if="!busy" class="ic inv" />{{ t("一键安装新版本") }}</Btn>
          <Btn :variant="isMac ? 'out' : 'primary'" size="big" @click="redetect"><RefreshCw :class="['ic', { inv: !isMac }]" />{{ t("重新检测") }}</Btn>
        </div>
        <div class="su-alt"><Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn></div>
      </template>

      <!-- Windows：未找到 / 仍未找到 -->
      <template v-else-if="screen === 'windows'">
        <div class="su-ic warn"><Terminal /></div>
        <h1>{{ rechecked ? t('仍未找到 svn 命令行工具') : t('未找到 svn 命令行工具') }}</h1>
        <p class="su-p">{{ rechecked ? t('已经查过下面这些位置。如果刚装完，可能要重新打开 OpenSvn 才能读到新的 PATH。') : t('OpenSvn 需要 svn.exe 才能工作。推荐安装 SlikSVN，它只包含命令行工具，体积小。') }}</p>
        <div v-if="rechecked" class="su-scan" style="margin-bottom: 14px">
          <div v-for="p in SCAN_WIN" :key="p" class="su-sc">
            <span class="su-sc-i"><X /></span><span class="mono">{{ p }}</span><span class="su-sc-r">{{ t("没有", { ctx: "scan" }) }}</span>
          </div>
        </div>
        <div class="su-opts">
          <div class="su-card">
            <div class="su-oh"><b>{{ t("安装 SlikSVN") }}</b><span class="su-tag">{{ t("推荐") }}</span></div>
            <p>{{ t("下载 64 位安装包，按默认选项安装即可。安装程序会请求管理员权限，OpenSvn 不会替你执行。") }}</p>
            <Btn variant="ton" @click="openDownload"><ExternalLink class="ic sm" />{{ t("打开 SlikSVN 下载页") }}</Btn>
          </div>
          <div class="su-card">
            <div class="su-oh"><b>{{ t("已装 TortoiseSVN") }}</b></div>
            <p>{{ t("TortoiseSVN 默认不装命令行工具。重新运行它的安装程序，选「修改」，勾选 command line client tools。") }}</p>
            <Btn variant="link" @click="pickPath"><FolderOpen class="ic sm" />{{ t("手动指定 svn 路径") }}</Btn>
          </div>
        </div>
        <div class="su-acts"><Btn variant="primary" size="big" @click="redetect"><RefreshCw class="ic inv" />{{ t("重新检测") }}</Btn></div>
      </template>

      <!-- 手动指定的不是 svn -->
      <template v-else-if="screen === 'manualBad'">
        <div class="su-ic red"><CircleAlert /></div>
        <h1>{{ t("这个文件不是可用的 svn") }}</h1>
        <p class="su-p"><T k="运行 {flag} 没有得到 svn 的版本信息。请选择 svn 可执行文件本身，不是它所在的文件夹或快捷方式。"><template #flag><span class="mono">--version</span></template></T></p>
        <div class="su-card">
          <div class="su-kv"><span class="su-kk">{{ t("你选择的") }}</span><span class="mono">{{ bad?.path }}</span></div>
          <div class="su-raw-l">{{ t("输出") }}</div>
          <div class="su-raw">{{ bad?.out }}</div>
        </div>
        <div class="su-acts">
          <Btn variant="primary" size="big" @click="pickPath"><FolderOpen class="ic inv" />{{ t("重新选择") }}</Btn>
          <Btn variant="out" size="big" @click="redetect"><RefreshCw class="ic" />{{ t("重新检测") }}</Btn>
        </div>
      </template>

      <!-- 完成 -->
      <template v-else-if="screen === 'done'">
        <div class="su-ic ok"><CircleCheck /></div>
        <h1>{{ t("svn 已就绪") }}</h1>
        <p class="su-p"><T k="{path}，版本 {version}"><template #path><span class="mono">{{ found?.path }}</span></template><template #version><span class="mono">{{ found?.version }}</span></template></T></p>
        <div class="su-acts"><Btn variant="primary" size="big" @click="start">{{ t("开始使用") }}</Btn></div>
      </template>

      <!-- 检测本身失败 -->
      <template v-else>
        <div class="su-ic red"><CircleAlert /></div>
        <h1>{{ t("无法检测 svn") }}</h1>
        <p class="su-p">{{ svn.error || t('检测 svn 环境时出错，请重试，或手动指定 svn 路径。') }}</p>
        <div class="su-acts">
          <Btn variant="primary" size="big" @click="redetect"><RefreshCw class="ic inv" />{{ t("重新检测") }}</Btn>
          <Btn variant="out" size="big" @click="pickPath"><FolderOpen class="ic" />{{ t("手动指定 svn 路径") }}</Btn>
        </div>
      </template>
    </div>
  </div>
</template>
