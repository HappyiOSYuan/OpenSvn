<script setup lang="ts">
import { TriangleAlert } from "lucide-vue-next";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { useUiStore } from "../../stores/ui";
import { computed } from "vue";

const ui = useUiStore();
const validity = computed(() => {
  const c = ui.cert.info;
  if (!c || (!c.valid_from && !c.valid_until)) return "—";
  return `${c.valid_from || "—"} 至 ${c.valid_until || "—"}`;
});
</script>

<template>
  <Dialog :open="ui.cert.open" title="无法验证服务器证书" size="lg" split :backdrop-close="false" @close="ui.answerCert('reject')">
    <template #icon><TriangleAlert class="ic md tint-amber" /></template>
    <div class="panel-note">此服务器使用了自签名证书，无法通过系统信任链验证。请核对以下信息后决定是否信任。</div>
    <div class="kv-box">
      <div class="kv-row"><span class="kv-k">主机</span><span class="kv-v mono">{{ ui.cert.info?.host || "—" }}</span></div>
      <div class="kv-row"><span class="kv-k">指纹</span><span class="kv-v mono">{{ ui.cert.info?.fingerprint || "—" }}</span></div>
      <div class="kv-row"><span class="kv-k">有效期</span><span class="kv-v mono">{{ validity }}</span></div>
      <div class="kv-row"><span class="kv-k">颁发者</span><span class="kv-v mono">{{ ui.cert.info?.issuer || "—" }}</span></div>
    </div>
    <template #footer>
      <Btn @click="ui.answerCert('reject')">拒绝</Btn>
      <div class="btn-row">
        <Btn @click="ui.answerCert('once')">仅本次信任</Btn>
        <Btn variant="primary" @click="ui.answerCert('permanent')">永久信任</Btn>
      </div>
    </template>
  </Dialog>
</template>
