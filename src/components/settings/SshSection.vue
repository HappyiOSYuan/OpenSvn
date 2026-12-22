<script setup lang="ts">
import { Check, ChevronDown } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { openDialog } from "../../api/bridge";
import type { SshProgram } from "../../api/types";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import Btn from "../ui/Btn.vue";
import Seg from "../ui/Seg.vue";
import { t } from "../../i18n";

/** 设置里的「ssh」（handoff 4.3）：svn+ssh 用哪个程序、密钥从哪里来。 */
const access = useAccessStore();
const win = computed(() => platformName.value === "windows");
const info = computed(() => access.ssh);
const prog = ref<SshProgram>({ kind: "system", path: null });
const open = ref(false);
const custom = ref("");

onMounted(async () => {
  document.addEventListener("mousedown", onDown, true);
  prog.value = (await access.loadSshProgram()) ?? { kind: "system", path: null };
  if (prog.value.kind === "custom") custom.value = prog.value.path ?? "";
  await access.loadSsh();
});
onBeforeUnmount(() => document.removeEventListener("mousedown", onDown, true));
function onDown(e: MouseEvent) {
  if (open.value && !(e.target as HTMLElement).closest(".ssh-dd")) open.value = false;
}

const PLINK_WIN = "C:\\Program Files\\TortoiseSVN\\bin\\TortoisePlink.exe";
const winKind = computed({
  get: () => (prog.value.kind === "system" ? "openssh" : prog.value.kind),
  set: (k: "openssh" | "tortoiseplink" | "custom") => {
    const next: SshProgram = k === "openssh" ? { kind: "system", path: null } : k === "tortoiseplink" ? { kind: "tortoiseplink", path: PLINK_WIN } : { kind: "custom", path: custom.value || null };
    prog.value = next;
    void access.setSshProgram(next);
  },
});
const WIN_OPTS = computed(() => [
  { value: "openssh" as const, label: "OpenSSH" },
  { value: "tortoiseplink" as const, label: "TortoisePlink" },
  { value: "custom" as const, label: t("自定义") },
]);
async function pickOther() {
  open.value = false;
  const p = await openDialog({ title: t("选择 ssh 程序") });
  const f = Array.isArray(p) ? p[0] : p;
  if (!f) return;
  prog.value = { kind: "openssh", path: f };
  await access.setSshProgram(prog.value);
}
function useSystem() {
  open.value = false;
  prog.value = { kind: "system", path: null };
  void access.setSshProgram(prog.value);
}
function saveCustom() {
  const next: SshProgram = { kind: "custom", path: custom.value.trim() || null };
  prog.value = next;
  void access.setSshProgram(next);
}
const label = computed(() => (prog.value.kind === "system" ? t("系统自带（{path}）", { path: info.value?.executable && info.value.executable !== "ssh" ? info.value.executable : "/usr/bin/ssh" }) : (prog.value.path ?? t("自定义"))));
const plink = computed(() => prog.value.kind === "tortoiseplink");
const exe = computed(() => info.value?.executable ?? "");
const keyText = computed(() => {
  const k = info.value?.keys ?? [];
  if (plink.value) return t("从 Pageant 读密钥；Pageant 没运行时连接会失败");
  if (!k.length) return t("~/.ssh 里没有密钥");
  const first = k[0].path.split(/[/\\]/).pop();
  const notes = `${k[0].encrypted ? t("（有口令）") : ""}${info.value?.agent_has_keys ? t("，在 ssh-agent 里") : ""}`;
  return t("用 {dir} 里的密钥和 ssh-agent；找到 {key}{notes}", { dir: win.value ? "%USERPROFILE%\\.ssh" : "~/.ssh", key: first ?? "", notes });
});
</script>

<template>
  <section id="st-ssh" class="st-sec">
    <h2 class="st-h">ssh<span class="set-hs">{{ t("地址以 svn+ssh:// 开头时用") }}</span></h2>
    <div class="st-card">
      <div class="st-row">
        <div><div class="st-l">{{ t("ssh 程序") }}</div><div class="st-sub">{{ win ? t("OpenSSH 是 Windows 自带的；用 TortoiseSVN 的话选 TortoisePlink") : t("默认用系统自带的 ssh") }}</div></div>
        <Seg v-if="win" v-model="winKind" :options="WIN_OPTS" />
        <div v-else class="ssh-dd">
          <Btn variant="out" size="sm" :on="open" aria-haspopup="menu" :aria-expanded="open" @click="open = !open"><span class="trunc ssh-l">{{ label }}</span><ChevronDown class="ic sm" /></Btn>
          <Transition name="pop">
            <div v-if="open" class="menu-pop ext-menu" role="menu">
              <button type="button" role="menuitemradio" :aria-checked="prog.kind === 'system'" class="side-menu-item" @click="useSystem"><span class="m-t">{{ t("系统自带") }}</span><span class="menu-check"><Check v-if="prog.kind === 'system'" class="ic" /></span></button>
              <div class="m-sep" />
              <button type="button" class="side-menu-item" @click="pickOther"><span class="m-t">{{ t("选择其他程序…") }}</span></button>
            </div>
          </Transition>
        </div>
      </div>
      <div v-if="winKind === 'custom'" class="st-row ah-sshc">
        <input v-model="custom" class="inp mono" type="text" spellcheck="false" placeholder='C:\path\to\plink.exe -batch' @blur="saveCustom" @keydown.enter="saveCustom" />
        <div class="st-sub">{{ t("要能在后台运行、不弹窗口（plink 加 -batch）") }}</div>
      </div>
      <div v-else-if="exe" class="st-row ah-sshp">
        <div class="mono ah-exe"><span class="trunc">{{ exe }}</span></div>
        <span v-if="info?.found" class="st-tag add">{{ t("找到了") }}</span>
        <span v-else class="st-tag conf">{{ t("没找到") }}</span>
      </div>
      <div class="st-row">
        <div><div class="st-l">{{ t("密钥") }}</div><div class="st-sub">{{ keyText }}</div></div>
      </div>
    </div>
  </section>
</template>
