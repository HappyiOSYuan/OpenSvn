<script setup lang="ts">
import { FolderOpen, RefreshCw, Trash2 } from "lucide-vue-next";
import { openDialog as open } from "../api/bridge";
import { computed, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import appIcon from "../assets/app-icon.png";
import { appInfo, svnAuthList, svnAuthRemove, svnDetect, svnSetCustomPath, toCommandError } from "../api/svn";
import type { SavedAccount, SvnDetection, ThemeMode } from "../api/types";
import PageTop from "../components/layout/PageTop.vue";
import Btn from "../components/ui/Btn.vue";
import ConfirmDialog from "../components/ui/ConfirmDialog.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import Seg from "../components/ui/Seg.vue";
import { useSettingsStore } from "../stores/settings";
import { useSvnStore } from "../stores/svn";
import { useToastStore } from "../stores/toast";

const router = useRouter();
const settings = useSettingsStore();
const svn = useSvnStore();
const toast = useToastStore();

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

const themeOptions: { value: ThemeMode; label: string }[] = [
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
  { value: "system", label: "跟随系统" },
];

async function refresh() {
  try {
    const info = await appInfo();
    version.value = info.version;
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
const removing = ref<SavedAccount | null>(null);
const removeBusy = ref(false);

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

function cacheNote(a: SavedAccount): string {
  switch (a.password_cache) {
    case "keychain":
      return "密码保存在系统钥匙串";
    case "wincrypt":
      return "密码保存在 Windows 凭据加密";
    case "simple":
      return "密码以明文保存在 svn 配置目录";
    default:
      return "";
  }
}

async function confirmRemove() {
  const a = removing.value;
  if (!a) return;
  removeBusy.value = true;
  try {
    await svnAuthRemove(a.realm, a.username);
    removing.value = null;
    toast.success("已清除");
    await loadAccounts();
  } catch (e) {
    removing.value = null;
    toast.error(toCommandError(e).message);
  } finally {
    removeBusy.value = false;
  }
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
  <PageTop title="设置" />
  <div class="settings-scroll" style="overflow-y: auto">
    <div class="settings-inner">
      <div class="set-sec">
        <div class="set-h">svn 环境</div>
        <div class="set-card">
          <div class="set-row">
            <div class="set-label">svn 路径</div>
            <div class="set-val mono trunc selectable">{{ shownPath || "未检测到" }}</div>
          </div>
          <div class="set-row">
            <div class="set-label">版本</div>
            <div class="set-val">
              <span class="mono">{{ shownVersion || "—" }}</span>
              <span v-if="found" class="pill green">可用</span>
              <span v-else-if="old" class="pill amber">版本过低</span>
              <span v-else class="pill red">不可用</span>
            </div>
          </div>
          <div class="set-row">
            <div class="set-label">来源</div>
            <div class="set-val">{{ sourceLabel }}</div>
          </div>
          <div class="set-row foot">
            <Btn @click="change"><FolderOpen class="ic sm" />更换</Btn>
            <Btn :loading="detecting" @click="redetect"><RefreshCw v-if="!detecting" class="ic sm" />重新检测</Btn>
          </div>
        </div>
      </div>
      <div class="set-sec">
        <div class="set-h">外观</div>
        <div class="set-card">
          <div class="set-row">
            <div>
              <div class="set-label">主题模式</div>
              <div class="set-sub">选择界面浅色、深色或跟随系统外观</div>
            </div>
            <Seg :model-value="settings.theme" :options="themeOptions" @update:model-value="settings.setTheme($event)" />
          </div>
        </div>
      </div>
      <div class="set-sec">
        <div class="set-h">已保存的账号</div>
        <div class="set-card">
          <template v-if="accountsLoading">
            <div v-for="w in [210, 170]" :key="w" class="set-row">
              <div class="acc-sk"><Skeleton :w="w" /><Skeleton class="soft" :w="96" /></div>
              <Skeleton class="soft" :w="52" :h="30" />
            </div>
          </template>
          <div v-else-if="accountsError" class="set-row">
            <pre class="acc-err selectable">{{ accountsError }}</pre>
            <Btn @click="loadAccounts"><RefreshCw class="ic sm" />重试</Btn>
          </div>
          <div v-else-if="accounts.length === 0" class="set-row acc-empty">还没有保存的账号。连接需要登录的服务器时，勾选「记住密码」就会出现在这里。</div>
          <template v-else>
            <div v-for="a in accounts" :key="a.realm + a.username" class="set-row">
              <div class="acc-info">
                <div class="set-val mono trunc selectable" :title="a.realm">{{ a.server }}</div>
                <div class="acc-user"><span class="acc-name selectable">{{ a.username }}</span><span v-if="cacheNote(a)" class="set-sub acc-note">{{ cacheNote(a) }}</span></div>
              </div>
              <Btn class="acc-clear" @click="removing = a">清除</Btn>
            </div>
          </template>
        </div>
      </div>
      <div class="set-sec">
        <div class="set-h">关于</div>
        <div class="set-card">
          <div class="set-row">
            <div class="about-brand">
              <img class="about-logo app-icon-img" :src="appIcon" alt="" />
              <div>
                <div class="set-label">OpenSvn</div>
                <div class="set-sub">跨平台 Subversion 桌面客户端</div>
              </div>
            </div>
            <div v-if="version" class="set-val mono muted">v{{ version }}</div>
          </div>
        </div>
      </div>
    </div>
  </div>

  <ConfirmDialog
    :open="!!removing"
    title="清除登录信息"
    :desc="removing ? `清除 ${removing.username} 在 ${removing.server} 的登录信息？下次连接这台服务器时会重新要求登录。` : ''"
    :icon="Trash2"
    confirm-label="清除"
    :busy="removeBusy"
    @confirm="confirmRemove"
    @close="removing = null"
  />
</template>
