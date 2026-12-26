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
import { langSetting, setLangSetting, t, type LangSetting } from "../i18n";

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
  if (f.source === "custom") return t("手动指定");
  if (f.source === "bundled") return t("内置");
  return /homebrew|Cellar|\/usr\/local\/bin/i.test(f.path) ? "Homebrew" : t("系统");
});

const themeOptions = computed<{ value: ThemeMode; label: string; icon: typeof Sun }[]>(() => [
  { value: "light", label: t("浅色"), icon: Sun },
  { value: "dark", label: t("深色"), icon: Moon },
  { value: "system", label: t("跟随系统"), icon: Monitor },
]);
// The two languages are always written in their own words.
const langOptions = computed<{ value: LangSetting; label: string }[]>(() => [
  { value: "system", label: t("跟随系统") },
  // i18n-ignore: the language's own name, the same in every language
  { value: "zh", label: "简体中文" },
  { value: "en", label: "English" },
]);

const autoRefreshOptions = computed<{ value: "on" | "off"; label: string }[]>(() => [
  { value: "on", label: t("开", { ctx: "switch" }) },
  { value: "off", label: t("关", { ctx: "switch" }) },
]);
const autoRefreshModel = computed<"on" | "off">(() => (settings.autoRefresh ? "on" : "off"));
const preflightOptions = computed<{ value: "on" | "off"; label: string }[]>(() => [
  { value: "on", label: t("先提示") },
  { value: "off", label: t("直接更新") },
]);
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
const accountsSub = computed(() => (isMac ? t("svn 记住密码的服务器账号，密码保存在钥匙串里") : t("svn 记住密码的服务器账号，密码保存在这台电脑上")));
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
const keepOptions = computed(() => ["7", "14", "30"].map((value) => ({ value, label: t("{n} 天", { n: value }) })));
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
  return u && u.stash_count > 0 ? t("只存在这台电脑上，不会上传到服务器；{copies} 个工作副本共 {n} 条", { copies: u.workspaces.length, n: u.stash_count }) : t("只存在这台电脑上，不会上传到服务器");
});
const usageSub = computed(() => {
  const u = tm.usage;
  return u && u.total_count > 0 ? t("只存在这台电脑上，{copies} 个工作副本共 {n} 条", { copies: u.workspaces.length, n: u.total_count }) : t("只存在这台电脑上");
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
  const picked = await open({ multiple: false, directory: false, title: t("选择 svn 可执行文件") });
  if (typeof picked !== "string") return;
  try {
    const d = await svnSetCustomPath(picked);
    detection.value = d;
    svn.apply(d);
    toast.success(() => t("已更新 svn 路径"));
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
  <div class="st-bar"><h1>{{ t("设置") }}</h1></div>
  <div class="st-scroll">
    <div class="st-in">
      <section class="st-sec">
        <h2 class="st-h">{{ t("svn 环境") }}</h2>
        <div class="st-card">
          <div class="st-row">
            <div class="st-l">{{ t("svn 路径") }}</div>
            <div class="st-v mono selectable"><Skeleton v-if="detecting" :w="220" :h="11" /><span v-else class="trunc">{{ shownPath || t("未检测到") }}</span></div>
          </div>
          <div class="st-row">
            <div class="st-l">{{ t("版本") }}</div>
            <div class="st-v">
              <Skeleton v-if="detecting" :w="64" :h="11" />
              <template v-else>
                <span class="mono">{{ shownVersion || "—" }}</span>
                <span v-if="found" class="st-tag add">{{ t("可用") }}</span>
                <span v-else-if="old" class="st-tag mod">{{ t("版本过低") }}</span>
                <span v-else class="st-tag conf">{{ t("不可用") }}</span>
              </template>
            </div>
          </div>
          <div class="st-row">
            <div class="st-l">{{ t("来源") }}</div>
            <div class="st-v"><Skeleton v-if="detecting" :w="96" :h="11" /><template v-else>{{ sourceLabel }}</template></div>
          </div>
          <div class="st-row foot">
            <Btn variant="out" size="sm" @click="change"><FolderOpen class="ic sm" />{{ t("更换") }}</Btn>
            <Btn variant="out" size="sm" :disabled="detecting" @click="redetect"><LoaderCircle v-if="detecting" class="ic sm spin" /><RefreshCw v-else class="ic sm" />{{ detecting ? t("正在检测…") : t("重新检测") }}</Btn>
          </div>
        </div>
      </section>

      <section class="st-sec">
        <h2 class="st-h">{{ t("外观") }}</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("主题模式") }}</div>
              <div class="st-sub">{{ t("选择界面浅色、深色或跟随系统外观") }}</div>
            </div>
            <Seg :model-value="settings.theme" :options="themeOptions" @update:model-value="settings.setTheme($event)" />
          </div>
          <Transition name="st-sub">
            <div v-if="settings.theme === 'system'" class="st-subrow">
              <div class="st-subrow-in"><div class="st-sub"><Info />{{ systemDark ? t("系统当前是深色外观，切换系统外观后这里会立即跟着变") : t("系统当前是浅色外观，切换系统外观后这里会立即跟着变") }}</div></div>
            </div>
          </Transition>
          <div class="st-row">
            <div class="st-l">{{ t("语言") }}</div>
            <Seg :model-value="langSetting" :options="langOptions" :aria-label="t('语言')" @update:model-value="setLangSetting($event)" />
          </div>
        </div>
      </section>

      <section class="st-sec">
        <h2 class="st-h">{{ t("通用") }}</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("自动刷新改动") }}</div>
              <div class="st-sub">{{ t("监听文件变化，只重新检查改过的文件。关闭后需要手动刷新") }}</div>
            </div>
            <Seg :model-value="autoRefreshModel" :options="autoRefreshOptions" @update:model-value="setAutoRefresh($event)" />
          </div>
        </div>
      </section>

      <section id="st-update" class="st-sec">
        <h2 class="st-h">{{ t("更新", { ctx: "svn" }) }}</h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("更新前提示可能冲突的文件") }}</div>
              <div class="st-sub">{{ t("服务器改了你也改过的文件时，先列出来，可以逐个选以哪边为准") }}</div>
            </div>
            <Seg :model-value="preflightModel" :options="preflightOptions" @update:model-value="settings.setUpdatePreflight($event === 'on')" />
          </div>
          <Transition name="st-sub">
            <div v-if="!settings.updatePreflight" class="st-subrow">
              <div class="st-subrow-in"><div class="st-sub"><Info />{{ t("「更新」旁边的菜单里还有「先看看会和哪些文件冲突…」") }}</div></div>
            </div>
          </Transition>
        </div>
      </section>

      <IncomingNotifySection />

      <ExtToolsSection />

      <TerminalSection />

      <IssueSection />

      <section id="st-snap" ref="snapEl" class="st-sec">
        <h2 class="st-h">{{ t("时光机") }}<span class="set-hs">{{ t("OpenSvn 自动存的，退回到操作之前") }}</span></h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("保留时长") }}</div>
              <div class="st-sub">{{ t("超过时长的会自动删除") }}</div>
            </div>
            <Seg :model-value="keepModel" :options="keepOptions" @update:model-value="tm.setRetention(Number($event) as 7 | 14 | 30)" />
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("每个工作副本的空间上限") }}</div>
              <div class="st-sub">{{ t("超出时从最早的开始删除，最近 1 条始终保留") }}</div>
            </div>
            <Seg :model-value="quotaModel" :options="quotaOptions" @update:model-value="tm.setQuota(Number($event) as 200 | 500 | 1024)" />
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("当前已用") }}</div>
              <div class="st-sub">{{ usageSub }}</div>
            </div>
            <div class="st-v mono">{{ usedText }}</div>
          </div>
          <div class="st-row foot">
            <span class="st-sub st-snap-note">{{ t("单个文件超过 50 MB 时不存") }}</span>
            <Btn variant="red-soft" size="sm" :disabled="!tm.usage?.total_count" @click="clearing = true"><Trash2 class="ic sm" />{{ t("清空时光机") }}</Btn>
          </div>
        </div>
      </section>

      <section id="st-stash" class="st-sec">
        <h2 class="st-h">{{ t("贮藏", { ctx: "title" }) }}<span class="set-hs">{{ t("把一部分改动挪开，以后再拿回来") }}</span></h2>
        <div class="st-card">
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("保留") }}</div>
              <div class="st-sub">{{ t("贮藏不会自动删除，拿回来时选「取回并删除」或者手动删除才会释放空间") }}</div>
            </div>
            <div class="st-v">{{ t("一直保留") }}</div>
          </div>
          <div class="st-row">
            <div>
              <div class="st-l">{{ t("当前已用") }}</div>
              <div class="st-sub">{{ stashSub }}</div>
            </div>
            <div class="st-v mono">{{ stashText }}</div>
          </div>
        </div>
      </section>

      <CacheSection />

      <section class="st-sec">
        <h2 class="st-h">{{ t("服务器登录") }}</h2>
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
            <Btn variant="out" size="sm" @click="loadAccounts"><RefreshCw class="ic sm" />{{ t("重试") }}</Btn>
          </div>
          <div v-else class="st-row">
            <div>
              <div class="st-l">{{ t("已保存的登录信息") }}</div>
              <div class="st-sub">{{ accountsSub }}</div>
            </div>
            <div class="st-row-end">
              <span class="st-count">{{ accounts.length === 0 ? t("没有") : t("{n} 个", { n: accounts.length }) }}</span>
              <Btn variant="out" size="sm" :disabled="accounts.length === 0" @click="managing = true">{{ t("管理…") }}</Btn>
            </div>
          </div>
        </div>
      </section>

      <CertSection />

      <SshSection />

      <CmdLogSection />

      <UpdateSettings />

      <section class="st-sec">
        <h2 class="st-h">{{ t("关于") }}</h2>
        <div class="st-card">
          <div class="st-row">
            <div class="st-about">
              <img class="st-logo app-icon-img" :src="appIcon" alt="" />
              <div>
                <div class="st-l">OpenSvn</div>
                <div class="st-sub">{{ t("跨平台 Subversion 桌面客户端") }}</div>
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
    :title="t('清空时光机？')"
    :desc="t('将删除 {copies} 个工作副本的全部 {n} 条快照（{size}）。清理后，这些快照里的文件无法再从时光机恢复。工作副本里的文件不受影响。', { copies: tm.usage?.workspaces.length ?? 0, n: tm.usage?.total_count ?? 0, size: usedText })"
    :icon="Trash2"
    :confirm-label="t('清空时光机')"
    :busy="clearBusy"
    @confirm="confirmClear"
    @close="clearing = false"
  />
  <SavedAccountsDialog :open="managing" :accounts="accounts" @close="managing = false" @removed="onAccountRemoved" />
</template>
