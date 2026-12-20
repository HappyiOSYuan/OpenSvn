<script setup lang="ts">
import { FileKey, IdCard, Plus } from "lucide-vue-next";
import { computed, onMounted, ref } from "vue";
import { revealInFolder } from "../../api/bridge";
import type { CertDetails, ClientCertEntry } from "../../api/types";
import { platformName } from "../../platform";
import { useAccessStore } from "../../stores/access";
import { dayOf, hostOf } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";

/** 设置里的「客户端证书」（handoff 3.4）：每行一台服务器，查看、移除；移除是行内确认，确认后这一行向左滑出。 */
const access = useAccessStore();
const win = computed(() => platformName.value === "windows");
const asking = ref<string | null>(null);
const gone = ref<string | null>(null);
const viewing = ref<ClientCertEntry | null>(null);
const details = ref<CertDetails | null>(null);

onMounted(() => void access.loadCerts());

const how = (c: ClientCertEntry) => (c.passphrase === "keychain" ? (win.value ? "口令记在 Windows 凭据管理器里" : "口令记在钥匙串里") : "每次连接时输入口令");
const soon = (c: ClientCertEntry) => !c.expired && c.days_left <= 30;
const reduce = () => document.documentElement.classList.contains("rm");

async function confirmRemove(c: ClientCertEntry) {
  asking.value = null;
  gone.value = c.server;
  await new Promise((r) => window.setTimeout(r, reduce() ? 0 : 220));
  await access.removeCert(c.server);
  gone.value = null;
}
async function view(c: ClientCertEntry) {
  viewing.value = c;
  details.value = null;
  details.value = await access.inspectEntry(c);
}
function replace(c: ClientCertEntry) {
  viewing.value = null;
  access.addCert();
  access.certDlg.server = c.server;
}
</script>

<template>
  <section id="st-certs" class="st-sec">
    <h2 class="st-h">客户端证书<span class="set-hs">服务器要求双向认证时用</span></h2>
    <div class="st-card">
      <div v-if="!access.certs.length" class="st-row"><div><div class="st-l">还没有保存的证书</div><div class="st-sub">服务器要求客户端证书时，连接前会让你选一个，之后记在这里。</div></div></div>
      <template v-for="c in access.certs" :key="c.server">
        <div v-if="asking === c.server" class="st-row ah-rmrow">
          <p class="st-sub">移除后，下次连 {{ hostOf(c.server) }} 会再问你选证书。证书文件本身不会删除{{ c.passphrase === "keychain" ? "，" + (win ? "凭据管理器" : "钥匙串") + "里的口令会一起删掉" : "" }}。</p>
          <div class="ah-rb"><Btn variant="out" size="sm" @click="asking = null">取消</Btn><Btn variant="red" size="sm" @click="confirmRemove(c)">移除</Btn></div>
        </div>
        <div v-else :class="['st-row', { 'ah-gone': gone === c.server }]">
          <div class="ah-cert">
            <div class="st-l mono">{{ c.server }}</div>
            <div class="st-sub">{{ c.subject }}的证书，{{ dayOf(c.not_after) }} 到期，{{ how(c) }}<template v-if="!c.file_exists">；证书文件找不到了</template></div>
          </div>
          <div class="ah-rb">
            <span v-if="c.expired" class="st-tag conf">已过期</span>
            <span v-else-if="soon(c)" class="st-tag mod">{{ c.days_left }} 天后到期</span>
            <Btn variant="out" size="sm" @click="view(c)">查看</Btn>
            <Btn variant="out" size="sm" @click="asking = c.server">移除</Btn>
          </div>
        </div>
      </template>
      <div class="st-row foot">
        <span class="st-sub st-snap-note">证书文件留在原处，OpenSvn 只记住它的位置</span>
        <Btn variant="out" size="sm" @click="access.addCert()"><Plus class="ic sm" />添加证书</Btn>
      </div>
    </div>
  </section>

  <Dialog :open="!!viewing" :title="viewing ? hostOf(viewing.server) : ''" :width="520" :icon="IdCard" @close="viewing = null">
    <div v-if="viewing" class="rb-dlg ah-cview">
      <div class="kv-box ah-certkv">
        <div class="kv"><span class="muted">服务器</span><span class="mono">{{ viewing.server }}</span></div>
        <div class="kv"><span class="muted">颁发给</span><span>{{ viewing.subject }}</span></div>
        <div class="kv"><span class="muted">颁发者</span><span>{{ viewing.issuer }}</span></div>
        <div class="kv"><span class="muted">有效期</span><span class="mono">{{ dayOf(viewing.not_before) }} 到 {{ dayOf(viewing.not_after) }}</span><span v-if="viewing.expired" class="tag err">已过期</span></div>
        <div class="kv"><span class="muted">指纹 SHA-1</span><span class="mono fp">{{ viewing.fingerprint_sha1 }}</span></div>
        <div class="kv"><span class="muted">文件</span><span class="mono"><FileKey class="ic sm" /> {{ viewing.file }}</span></div>
        <div class="kv"><span class="muted">口令</span><span>{{ how(viewing) }}</span></div>
      </div>
      <p v-if="details && !details.has_private_key" class="note warn">这个文件里现在没有私钥。</p>
    </div>
    <template #footer>
      <Btn variant="out" @click="viewing = null">关闭</Btn>
      <Btn v-if="viewing" variant="out" @click="revealInFolder(viewing.file)">{{ win ? "在资源管理器中显示" : "在访达中显示" }}</Btn>
      <Btn v-if="viewing" variant="primary" @click="replace(viewing)">换证书</Btn>
    </template>
  </Dialog>
</template>
