<script setup lang="ts">
import { Bell, CircleCheck, FileText, TriangleAlert } from "lucide-vue-next";
import { computed, nextTick, ref } from "vue";
import type { PostCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import Banner from "./Banner.vue";
import Toggle from "./Toggle.vue";
import WebhookSection from "./WebhookSection.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const sv = useServerStore();
const c = computed(() => h.drafts["post-commit"] as PostCommitCfg);
const VARS = computed<[string, string][]>(() => [
  ["{rev}", t("版本号")],
  ["{author}", t("提交人")],
  ["{repo}", t("仓库名")],
]);
const ta = ref<HTMLTextAreaElement | null>(null);
async function insert(token: string) {
  const el = ta.value;
  if (!el) return;
  const at = el.selectionStart;
  c.value.message = c.value.message.slice(0, at) + token + c.value.message.slice(el.selectionEnd);
  await nextTick();
  el.focus({ preventScroll: true });
  el.setSelectionRange(at + token.length, at + token.length);
}
const rev = computed(() => (sv.repos.find((r) => r.name === sv.curRepo)?.youngest ?? 127) + 1);
const sample = computed(() =>
  c.value.message
    .trim()
    .split("{rev}").join(String(rev.value))
    .split("{repo}").join(sv.curRepo ?? "")
    .split("{author}").join(h.forms?.users[0]?.name ?? sv.users?.users[0]?.name ?? "user"),
);
</script>

<template>
  <Banner tone="info" :icon="Bell">{{ t("提交完成后版本已经入库，这里不会拦截提交。只用于向提交人显示提示文字，或发送群机器人通知。") }}</Banner>
  <section class="hk-blk" data-block="message">
    <div class="hk-blk-h">
      <span class="hk-blk-t"><FileText class="ic sm" />{{ t("提交成功后的提示文字") }}</span>
      <Toggle :on="c.message_enabled" :label="t('提交成功后显示自定义信息')" @toggle="c.message_enabled = !c.message_enabled" />
    </div>
    <div class="hk-blk-b">
      <div class="hk-sec-h hk-vars">
        <span class="hk-label">{{ t("提示内容") }}</span>
        <span class="hk-chips"><span class="hk-muted">{{ t("插入变量") }}</span><button v-for="v in VARS" :key="v[0]" type="button" class="hk-var" :disabled="!c.message_enabled" @click="insert(v[0])">{{ v[0] }} {{ v[1] }}</button></span>
      </div>
      <textarea ref="ta" v-model="c.message" class="ta2 hk-msg" :disabled="!c.message_enabled" maxlength="500" :aria-label="t('提交成功提示文字')" />
      <div class="hk-dual">
        <div class="hk-client">
          <div class="hk-client-h ok"><CircleCheck />{{ t("OpenSvn 客户端显示") }}</div>
          <pre data-preview="opensvn">{{ t("已提交 r{rev}", { rev }) }}
{{ sample }}</pre>
        </div>
        <div class="hk-client">
          <div class="hk-client-h warn"><TriangleAlert />{{ t("TortoiseSVN 与 svn 命令行显示") }}</div>
          <pre data-preview="other">Committed revision {{ rev }}.
Warning: post-commit hook failed (exit code 86) with output:
{{ sample }}</pre>
        </div>
      </div>
      <p class="hk-fine">{{ t("SVN 只在 post-commit 返回非零退出码时才把文字传回客户端。OpenSvn 会认出标记，显示为成功提示；其他客户端会显示成警告，提交本身已经成功。") }}</p>
    </div>
  </section>
  <WebhookSection v-model="c.notify" hook="post-commit" :title="t('发送到群机器人')" :safe="t('地址不通不影响提交')" />
</template>
