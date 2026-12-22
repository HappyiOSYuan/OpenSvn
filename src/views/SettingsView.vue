<script setup lang="ts">
import { FolderOpen, Info, LoaderCircle, Monitor, Moon, RefreshCw, Sun, Trash2 } from "lucide-vue-next";
import { openDialog as open } from "../api/bridge";
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import appIcon from "../assets/app-icon.png";
import { appInfo, svnAuthList, svnDetect, svnSetCustomPath, toCommandError } from "../api/svn";
import type { SavedAccount, SvnDetection, ThemeMode } from "../api/types";
import ExtToolsSection from "../components/settings/ExtToolsSection.vue";
import IssueSection from "../components/settings/IssueSection.vue";
import CacheSection from "../components/settings/CacheSection.vue";
import TerminalSection from "../components/settings/TerminalSection.vue";
import CmdLogSection from "../components/settings/CmdLogSection.vue";
import UpdateSettings from "../components/updater/UpdateSettings.vue";
import CertSection from "../components/settings/CertSection.vue";
import SshSection from "../components/settings/SshSection.vue";
import SavedAccountsDialog from "../components/dialogs/SavedAccountsDialog.vue";
import Btn from "../components/ui/Btn.vue";
import ConfirmDialog from "../components/ui/ConfirmDialog.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import Seg from "../components/ui/Seg.vue";
import IncomingNotifySection from "../components/notify/IncomingNotifySection.vue";
import { useSettingsStore } from "../stores/settings";
import { useSvnStore } from "../stores/svn";
import { useTmStore } from "../stores/timemachine";
import { sizeText } from "../components/timemachine/tmUtil";
import { useToastStore } from "../stores/toast";
import { useWcStore } from "../stores/wc";
import "../styles/settings.css";

const router = useRouter();
const route = useRoute();
const tm = useTmStore();
const settings = useSettingsStore();
const svn = useSvnStore();
const toast = useToastStore();
const wc = useWcStore();

const detection = ref<SvnDetection | null>(svn.detection);
const version = ref("");
const detecting = ref(false);

const found = computed(() => (detection.value?.kind === "found" ? detection.value : null));
const old = computed(() => (detection.value?.kind === "too_old" ? detection.value : null));
const shownPath = computed(() => found.value?.path ?? old.value?.path ?? "");
const shownVersion = computed(() => found.value?.version ?? old.value?.version ?? "");

const sourceLabel = computed(() => {
  const f = found.value;
  if (!f) return "—";
  if (f.source === "custom") return "手动指定";
  if (f.source === "bundled") return "内置";
  return /homebrew|Cellar|\/usr\/local\/bin/i.test(f.path) ? "Homebrew" : "系统";
});

const themeOptions: { value: ThemeMode; label: string; icon: typeof Sun }[] = [
  { value: "light", label: "浅色", icon: Sun },
  { value: "dark", label: "深色", icon: Moon },
  { value: "system", label: "跟随系统", icon: Monitor },
];

const autoRefreshOptions: { value: "on" | "off"; label: string }[] = [
  { value: "on", label: "开" },
  { value: "off", label: "关" },
];
const autoRefreshModel = computed<"on" | "off">(() => (settings.autoRefresh ? "on" : "off"));
const preflightOptions: { value: "on" | "off"; label: string }[] = [
  { value: "on", label: "先提示" },
  { value: "off", label: "直接更新" },
];
const preflightModel = computed<"on" | "off">(() => (settings.updatePreflight ? "on" : "off"));

async function setAutoRefresh(v: "on" | "off") {
  const on = v === "on";
  await settings.setAutoRefresh(on);
  await wc.applyAutoRefresh(on);
}

// 跟随系统时，下面一行说明系统当前的外观；系统外观变了这里立即跟着变。
const media = window.matchMedia("(prefers-color-scheme: dark)");
const systemDark = ref(media.matches);
const onMedia = () => (systemDark.value = media.matches);
media.addEventListener("change", onMedia);
onBeforeUnmount(() => media.removeEventListener("change", onMedia));

async function refresh() {
  try {
    const info = await appInfo();
    version.value = (await window.opensvn?.appVersion?.().catch(() => "")) || info.version;
    detection.value = info.svn;
    svn.apply(info.svn);
  } catch {
    detection.value = svn.detection;
  }
}
onMounted(refresh);

// ---- saved accounts ----
const accounts = ref<SavedAccount[]>([]);
const accountsLoading = ref(true);
const accountsError = ref("");
const managing = ref(false);
const isMac = /Mac/i.test(navigator.platform) || /Mac OS/i.test(navigator.userAgent);
const accountsSub = `svn 记住密码的服务器账号，密码${isMac ? "保存在钥匙串里" : "保存在这台电脑上"}`;
function onAccountRemoved(a: SavedAccount) {
  accounts.value = accounts.value.filter((x) => !(x.realm === a.realm && x.username === a.username));
}

async function loadAccounts() {
  accountsLoading.value = true;
  accountsError.value = "";
  try {
    accounts.value = await svnAuthList();
  } catch (e) {
    accountsError.value = toCommandError(e).message;
  } finally {
    accountsLoading.value = false;
  }
}
onMounted(loadAccounts);

// ---- 时光机、贮藏 ----
const snapEl = ref<HTMLElement | null>(null);
const clearing = ref(false);
const clearBusy = ref(false);
const keepOptions = [
  { value: "7", label: "7 天" },
  { value: "14", label: "14 天" },
  { value: "30", label: "30 天" },
];
const quotaOptions = [
  { value: "200", label: "200 MB" },
  { value: "500", label: "500 MB" },
  { value: "1024", label: "1 GB" },
];
const keepModel = computed(() => String(tm.retentionDays));
const quotaModel = computed(() => String(tm.quotaMb));
const usedText = computed(() => sizeText(tm.usage?.total_bytes ?? 0));
const stashText = computed(() => sizeText(tm.usage?.stash_bytes ?? 0));
const stashSub = computed(() => {
  const u = tm.usage;
  return u && u.stash_count > 0 ? `只存在这台电脑上，不会上传到服务器；${u.workspaces.length} 个工作副本共 ${u.stash_count} 条` : "只存在这台电脑上，不会上传到服务器";
});
const usageSub = computed(() => {
  const u = tm.usage;
  return u && u.total_count > 0 ? `只存在这台电脑上，${u.workspaces.length} 个工作副本共 ${u.total_count} 条` : "只存在这台电脑上";
});
async function loadSnapshots() {
  await tm.loadSettings();
  await tm.refreshUsage();
}
onMounted(async () => {
  await loadSnapshots();
  if (route.query.section === "ext") {
    await nextTick();
    document.getElementById("st-ext")?.scrollIntoView({ block: "start", behavior: document.documentElement.classList.contains("rm") ? "auto" : "smooth" });
  }
  const target = { notify: "st-notify", certs: "st-certs", ssh: "st-ssh", cache: "st-cache", issue: "st-issue", terminal: "st-terminal", log: "st-log" }[String(route.query.section)];
  if (target) {
    await nextTick();
    document.getElementById(target)?.scrollIntoView({ block: "start", behavior: document.documentElement.classList.contains("rm") ? "auto" : "smooth" });
  }
  if (route.query.section === "snapshots") {
    await nextTick();
    snapEl.value?.scrollIntoView({ block: "start", behavior: document.documentElement.classList.contains("rm") ? "auto" : "smooth" });
  }
});
async function confirmClear() {
  clearBusy.value = true;
  await tm.clearAll();
  clearBusy.value = false;
  clearing.value = false;
}

async function change() {
  const picked = await open({ multiple: false, directory: false, title: "选择 svn 可执行文件" });
  if (typeof picked !== "string") return;
  try {
    const d = await svnSetCustomPath(picked);
    detection.value = d;
    svn.apply(d);
    toast.success("已更新 svn 路径");
    await refresh();
  } catch (e) {
    toast.error(toCommandError(e).message);
  }
}

async function redetect() {
  detecting.value = true;
  try {
    const d = await svnDetect();
    detection.value = d;
    svn.apply(d);
    if (d.kind === "not_found") await router.push("/setup");
  } catch (e) {
    toast.error(toCommandError(e).message);
  } finally {
    detecting.value = false;
  }
}
</script>

<template>
  <div class="st-bar"><h1>设置</h1></div>
  <div class="st-scroll">
    <div class="st-in">
      <section class="st-sec">
        <h2 class="st-h">svn 环境</h2>
        <div class="st-card">
          <div class="st-row">
            <div class="st-l">svn 路径</div>
            <div class="st-v mono selectable"><Skeleton v-if="detecting" :w="220" :h="11" /><span v-else class="trunc">{{ shownPath || "未检测到" }}</span></div>
          </div>
          <div class="st-row">
            <div class="st-l">版本</div>
            <div class="st-v">
              <Skeleton v-if="detecting" :w="64" :h="11" />
              <template v-else>
                <span class="mono">{{ shownVersion || "—" }}</span>
                <span v-if="found" class="st-tag add">可用</span>
                <span v-else-if="old" class="st-tag mod">版本过低</span>
                <span v-else class="st-tag conf">不可用</span>
              </template>
            </div>
          </div>
          <div class="st-row">
            <div class="st-l">来源</div>
            <div class="st-v"><Skeleton v-if="detecting" :w="96" :h="11" /><template v-else>{{ sourceLabel }}</template></div>
          </div>
          <div class="st-row foot">
            <Btn variant="out" size="sm" @click="change"><FolderOpen class="ic sm" />更换</Btn>
            <Btn variant="out" size="sm" :disabled="detecting" @click="redetect"><LoaderCircle v-if="detecting" class="ic sm spin" /><RefreshCw v-else class="ic sm" />{{ detecting ? "正在检测…" : "重新检测" }}</Btn>
          </div>
        </div>
      </section>

      <section class="st-sec">
        <h2 class="st-h">外观</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">主题模式</div>
              <div class="st-sub">选择界面浅色、深色或跟随系统外观</div>
            </div>
            <Seg :model-value="settings.theme" :options="themeOptions" @update:model-value="settings.setTheme($event)" />
          </div>
          <Transition name="st-sub">
            <div v-if="settings.theme === 'system'" class="st-subrow">
              <div class="st-subrow-in"><div class="st-sub"><Info />系统当前是{{ systemDark ? "深色" : "浅色" }}外观，切换系统外观后这里会立即跟着变</div></div>
            </div>
          </Transition>
        </div>
      </section>

      <section class="st-sec">
        <h2 class="st-h">通用</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">自动刷新改动</div>
              <div class="st-sub">监听文件变化，只重新检查改过的文件。关闭后需要手动刷新</div>
            </div>
            <Seg :model-value="autoRefreshModel" :options="autoRefreshOptions" @update:model-value="setAutoRefresh($event)" />
          </div>
        </div>
      </section>

      <section id="st-update" class="st-sec">
        <h2 class="st-h">更新</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">更新前提示可能冲突的文件</div>
              <div class="st-sub">服务器改了你也改过的文件时，先列出来，可以逐个选以哪边为准</div>
            </div>
            <Seg :model-value="preflightModel" :options="preflightOptions" @update:model-value="settings.setUpdatePreflight($event === 'on')" />
          </div>
          <Transition name="st-sub">
            <div v-if="!settings.updatePreflight" class="st-subrow">
              <div class="st-subrow-in"><div class="st-sub"><Info />「更新」旁边的菜单里还有「先看看会和哪些文件冲突…」</div></div>
            </div>
          </Transition>
        </div>
      </section>

      <IncomingNotifySection />

      <ExtToolsSection />

      <TerminalSection />

      <IssueSection />

      <section id="st-snap" ref="snapEl" class="st-sec">
        <h2 class="st-h">时光机<span class="set-hs">OpenSvn 自动存的，退回到操作之前</span></h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">保留时长</div>
              <div class="st-sub">超过时长的会自动删除</div>
            </div>
            <Seg :model-value="keepModel" :options="keepOptions" @update:model-value="tm.setRetention(Number($event) as 7 | 14 | 30)" />
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">每个工作副本的空间上限</div>
              <div class="st-sub">超出时从最早的开始删除，最近 1 条始终保留</div>
            </div>
            <Seg :model-value="quotaModel" :options="quotaOptions" @update:model-value="tm.setQuota(Number($event) as 200 | 500 | 1024)" />
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">当前已用</div>
              <div class="st-sub">{{ usageSub }}</div>
            </div>
            <div class="st-v mono">{{ usedText }}</div>
          </div>
          <div class="st-row foot">
            <span class="st-sub st-snap-note">单个文件超过 50 MB 时不存</span>
            <Btn variant="red-soft" size="sm" :disabled="!tm.usage?.total_count" @click="clearing = true"><Trash2 class="ic sm" />清空时光机</Btn>
          </div>
        </div>
      </section>

      <section id="st-stash" class="st-sec">
        <h2 class="st-h">贮藏<span class="set-hs">把一部分改动挪开，以后再拿回来</span></h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">保留</div>
              <div class="st-sub">贮藏不会自动删除，拿回来时选「取回并删除」或者手动删除才会释放空间</div>
            </div>
            <div class="st-v">一直保留</div>
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">当前已用</div>
              <div class="st-sub">{{ stashSub }}</div>
            </div>
            <div class="st-v mono">{{ stashText }}</div>
          </div>
        </div>
      </section>

      <CacheSection />

      <section class="st-sec">
        <h2 class="st-h">服务器登录</h2>
        <div class="st-card">
          <div v-if="accountsLoading" class="st-row">
            <div aria-hidden="true">
              <div class="st-sk-l"><Skeleton :w="124" :h="12" /></div>
              <div class="st-sk-sub"><Skeleton class="soft" :w="300" :h="10" /></div>
            </div>
            <div class="st-row-end" aria-hidden="true"><Skeleton class="soft" :w="26" :h="10" /><Skeleton shape="pill" :w="57" :h="26" /></div>
          </div>
          <div v-else-if="accountsError" class="st-row">
            <pre class="st-err selectable">{{ accountsError }}</pre>
            <Btn variant="out" size="sm" @click="loadAccounts"><RefreshCw class="ic sm" />重试</Btn>
          </div>
          <div v-else class="st-row">
            <div>
              <div class="st-l">已保存的登录信息</div>
              <div class="st-sub">{{ accountsSub }}</div>
            </div>
            <div class="st-row-end">
              <span class="st-count">{{ accounts.length === 0 ? "没有" : `${accounts.length} 个` }}</span>
              <Btn variant="out" size="sm" :disabled="accounts.length === 0" @click="managing = true">管理…</Btn>
            </div>
          </div>
        </div>
      </section>

      <CertSection />

      <SshSection />

      <CmdLogSection />

      <UpdateSettings />

      <section class="st-sec">
        <h2 class="st-h">关于</h2>
        <div class="st-card">
          <div class="st-row">
            <div class="st-about">
              <img class="st-logo app-icon-img" :src="appIcon" alt="" />
              <div>
                <div class="st-l">OpenSvn</div>
                <div class="st-sub">跨平台 Subversion 桌面客户端</div>
              </div>
            </div>
            <div v-if="version" class="st-v mono">v{{ version }}</div>
          </div>
        </div>
      </section>
    </div>
  </div>

  <ConfirmDialog
    :open="clearing"
    title="清空时光机？"
    :desc="`将删除 ${tm.usage?.workspaces.length ?? 0} 个工作副本的全部 ${tm.usage?.total_count ?? 0} 条快照（${usedText}）。清理后，这些快照里的文件无法再从时光机恢复。工作副本里的文件不受影响。`"
    :icon="Trash2"
    confirm-label="清空时光机"
    :busy="clearBusy"
    @confirm="confirmClear"
    @close="clearing = false"
  />
  <SavedAccountsDialog :open="managing" :accounts="accounts" @close="managing = false" @removed="onAccountRemoved" />
</template>
