<script setup lang="ts">
import { t } from "../../i18n";
import { ShieldAlert, ShieldCheck, TriangleAlert } from "lucide-vue-next";
import { computed } from "vue";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { useUiStore } from "../../stores/ui";
import "../../styles/setup.css";

const ui = useUiStore();
const validity = computed(() => {
  const c = ui.cert.info;
  if (!c || (!c.valid_from && !c.valid_until)) return "—";
  return t("{n} 至 {n2}", { n: c.valid_from || "—", n2: c.valid_until || "—" });
});
/** 后端从 svn 的说明里认出的问题；「不是受信任机构签发」已经在说明文字里，不重复。 */
const WARN: Record<string, string> = {
  get "cn-mismatch"() { return t("证书上的名称和服务器地址不一致"); },
  get expired() { return t("证书已过期"); },
  get "not-yet-valid"() { return t("证书还没到生效日期"); },
};
const warns = computed(() => (ui.cert.info?.failures ?? []).map((f) => WARN[f]).filter(Boolean));
</script>

<template>
  <!-- 必须选：点遮罩不关，只能拒绝或信任 -->
  <Dialog :open="ui.cert.open" :title="t('无法验证服务器证书')" :width="520" :icon="ShieldAlert" danger split :backdrop-close="false" @close="ui.answerCert('reject')">
    <p class="dlg-desc" style="margin-bottom: 6px">{{ t('这台服务器的证书不是由受信任的机构签发的。公司内网的 svn 服务器常用自签名证书，确认是你们自己的服务器后再信任。') }}</p>
    <div class="dg-kv">
      <div><span class="k">{{ t('服务器') }}</span><span class="v mono">{{ ui.cert.info?.host || "—" }}</span></div>
      <div v-if="ui.cert.info?.subject"><span class="k">{{ t('颁发给') }}</span><span class="v mono">{{ ui.cert.info.subject }}</span></div>
      <div><span class="k">{{ t('颁发者') }}</span><span class="v mono">{{ ui.cert.info?.issuer || "—" }}</span></div>
      <div><span class="k">{{ t('有效期') }}</span><span class="v mono">{{ validity }}</span></div>
      <div><span class="k">{{ ui.cert.info?.fingerprint_algo ? t("指纹 {fingerprint_algo}", { fingerprint_algo: ui.cert.info.fingerprint_algo }) : t("指纹") }}</span><span class="v mono">{{ ui.cert.info?.fingerprint || "—" }}</span></div>
      <div v-for="w in warns" :key="w" class="dg-warn"><TriangleAlert /><span>{{ w }}</span></div>
    </div>
    <template #footer>
      <Btn variant="out" @click="ui.answerCert('reject')">{{ t('拒绝') }}</Btn>
      <Btn variant="out" @click="ui.answerCert('once')">{{ t('仅本次信任') }}</Btn>
      <Btn variant="primary" @click="ui.answerCert('permanent')"><ShieldCheck class="ic sm inv" />{{ t('永久信任') }}</Btn>
    </template>
  </Dialog>
</template>
