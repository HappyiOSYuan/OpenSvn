<script setup lang="ts">
import LogLink from "../ui/LogLink.vue";
import { CircleAlert, FileKey, IdCard, Info, ShieldX, Upload } from "lucide-vue-next";
import { computed, nextTick, ref } from "vue";
import { openDialog } from "../../api/bridge";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import { dayOf, dirName, fileName } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Dialog from "../ui/Dialog.vue";
import { t } from "../../i18n";

/**
 * 客户端证书对话框（handoff 3）：服务器要求证书 → 选 .p12 / .pfx → 口令 → 连接；
 * 口令错、文件里没有私钥在本机就能判断；服务器拒绝（过期、不被信任）单独一屏。
 */
const access = useAccessStore();
const d = access.certDlg;
const hover = ref(false);
const passEl = ref<HTMLInputElement | null>(null);

const win = computed(() => platformName.value === "windows");
const keep = computed(() => (win.value ? t("记住口令，保存在 Windows 凭据管理器里") : t("记住口令，保存在这台电脑的钥匙串里")));
const rejected = computed(() => d.mode === "rejected");
const title = computed(() => (rejected.value ? t("服务器不接受这张证书") : d.mode === "add" ? t("添加客户端证书") : t("这台服务器要求客户端证书")));
const entry = computed(() => d.entry);
const rejectText = computed(() => {
  const e = d.rejected;
  if (!e) return "";
  if (e.cert_expired || e.reject_reason === "expired") return entry.value ? t("这张证书在 {date} 过期了。请管理员发一张新的。", { date: dayOf(entry.value.not_after) }) : t("这张证书已经过期了。请管理员发一张新的。");
  if (e.reject_reason === "unknown_ca") return t("服务器不认识这张证书的颁发机构。请管理员确认这张证书是不是发给你用在这台服务器上的。");
  if (e.reject_reason === "revoked") return t("这张证书已经被吊销了。请管理员发一张新的。");
  if (e.reject_reason === "bad_certificate") return t("服务器认为这张证书无效。请管理员确认证书和服务器对得上。");
  return t("服务器没有接受这张证书。请管理员确认它还能用。");
});
const canSubmit = computed(() => !!d.file && !d.fileError && !d.busy && (d.mode !== "add" || /^https:\/\/\S+$/i.test(d.server.trim())));

async function choose() {
  const picked = await openDialog({ title: t("选择客户端证书"), filters: [{ name: t("客户端证书"), extensions: ["p12", "pfx"] }, { name: t("所有文件"), extensions: ["*"] }] });
  const file = Array.isArray(picked) ? picked[0] : picked;
  if (file) await take(file);
}
async function take(file: string) {
  await access.pickCertFile(file);
  await nextTick();
  if (!d.fileError) passEl.value?.focus();
}
async function drop(e: DragEvent) {
  hover.value = false;
  const f = e.dataTransfer?.files?.[0];
  if (!f) return;
  const p = window.opensvn?.pathForFile?.(f) || "";
  if (p) await take(p);
}
function submit() {
  if (canSubmit.value) void access.submitCert();
}
</script>

<template>
  <Dialog :open="d.open" :title="title" :width="520" :icon="rejected ? ShieldX : IdCard" :danger="rejected" :backdrop-close="false" @close="access.cancelCert()">
    <div class="rb-dlg ah-cc">
      <p v-if="rejected" class="dlg-desc">{{ t("证书本身能打开，口令也对，但服务器在握手时拒绝了它。") }}</p>
      <p v-else-if="d.mode === 'add'" class="dlg-desc">{{ t("选好证书文件，下次连这台服务器时自动使用。") }}</p>
      <p v-else class="dlg-desc">{{ t("服务器要先核对你的证书才会建立连接（https 双向认证）。证书一般是管理员发的 .p12 或 .pfx。") }}</p>

      <div v-if="d.mode !== 'add'" class="kv-box">
        <div class="kv"><span class="muted">{{ t("服务器") }}</span><span class="mono">{{ d.server }}</span></div>
        <div v-if="d.action && !rejected" class="kv"><span class="muted">{{ t("正在做") }}</span><span>{{ d.action }}</span></div>
      </div>

      <template v-if="rejected">
        <div v-if="entry" class="kv-box ah-certkv">
          <div class="kv"><span class="muted">{{ t("颁发给") }}</span><span>{{ entry.subject }}</span></div>
          <div class="kv"><span class="muted">{{ t("颁发者") }}</span><span>{{ entry.issuer }}</span></div>
          <div class="kv"><span class="muted">{{ t("有效期") }}</span><span class="mono">{{ t("{from} 到 {to}", { from: dayOf(entry.not_before), to: dayOf(entry.not_after) }) }}</span><span v-if="entry.expired" class="tag err">{{ t("已过期") }}</span></div>
        </div>
        <div class="note red" role="alert"><CircleAlert class="ic" /><span>{{ rejectText }}</span></div>
        <template v-if="d.rejected?.message">
          <div class="raw-l">{{ t("svn 原始报错") }}<LogLink /></div>
          <pre class="raw selectable">{{ d.rejected.message }}</pre>
        </template>
      </template>

      <template v-else>
        <div v-if="d.mode === 'add'" class="fld">
          <label for="cc-server">{{ t("服务器") }}</label>
          <div><input id="cc-server" v-model="d.server" class="inp mono" type="text" placeholder="https://svn.example.com:443" spellcheck="false" autocapitalize="off" data-autofocus /></div>
        </div>
        <div class="fld top">
          <label>{{ t("证书") }}</label>
          <div>
            <div v-if="!d.file" :class="['ah-drop', { on: hover }]" @click="choose" @dragover.prevent="hover = true" @dragleave="hover = false" @drop.prevent="drop">
              <Upload /><span>{{ t("把 .p12 或 .pfx 文件拖到这里，或者") }}</span><Btn variant="out" size="sm" @click.stop="choose">{{ t("选择文件") }}</Btn>
            </div>
            <div v-else :class="['inp', 'ah-file', { err: !!d.fileError }]">
              <FileKey />
              <span class="ell"><b>{{ fileName(d.file) }}</b><span class="mono" :title="d.file">{{ dirName(d.file) }}</span></span>
              <Btn variant="ghost" size="xs" @click="choose">{{ t("更换") }}</Btn>
            </div>
            <div v-if="d.fileError" class="fe"><CircleAlert />{{ d.fileError }}</div>
          </div>
        </div>
        <div class="fld top">
          <label for="cc-pass">{{ t("口令") }}</label>
          <div>
            <input id="cc-pass" ref="passEl" v-model="d.pass" :class="['inp', { err: !!d.passError }]" type="password" autocomplete="off" :disabled="!d.file || !!d.fileError" :placeholder="d.file ? '' : t('先选证书文件')" @input="d.passError = ''" @keydown.enter.prevent="submit" />
            <div v-if="d.passError" class="fe"><CircleAlert />{{ d.passError }}</div>
            <div v-else class="fh" style="font-family: var(--ui)">{{ t("导出证书时设的口令，没有口令就留空") }}</div>
          </div>
        </div>
        <div class="opt-row"><Checkbox v-model="d.remember" :label="keep" /></div>
        <div v-if="d.error" class="note red" role="alert"><CircleAlert class="ic" /><span>{{ d.error }}</span></div>
        <div class="ah-ccf"><Info />{{ t("证书只用于这台服务器，下次连它时自动使用；在设置「客户端证书」里可以查看和移除。") }}</div>
      </template>
    </div>
    <template #footer>
      <Btn variant="out" @click="access.cancelCert()">{{ t("取消") }}</Btn>
      <Btn v-if="rejected" variant="primary" @click="access.chooseAnother()">{{ t("换一个证书") }}</Btn>
      <Btn v-else variant="primary" :loading="d.busy" :disabled="!canSubmit" @click="submit">{{ d.busy ? t("正在连接…") : d.mode === "add" ? t("保存") : t("连接") }}</Btn>
    </template>
  </Dialog>
</template>

<style>
/* English field names are wider than the Chinese ones. */
html[lang="en"] .rb-dlg.ah-cc .fld { grid-template-columns: 80px minmax(0, 1fr); }
</style>
