<script setup lang="ts">
import { Bell } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import * as api from "../../../api/server";
import type { HookName, HookNotify } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { usePodStore } from "../../../stores/pod";
import { useServerStore } from "../../../stores/server";
import { hideUrl, maskUrl } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import Banner from "./Banner.vue";
import Toggle from "./Toggle.vue";
import { t } from "../../../i18n";

/** The group robot address: a secret, masked unless it is being typed. */
const props = defineProps<{ hook: HookName; title: string; safe: string }>();
const notify = defineModel<HookNotify>({ required: true });
const h = useHooksStore();
const sv = useServerStore();
const pod = usePodStore();
const editing = ref(false);
const testing = ref(false);
/** The result of the last test of this address, from here or from the server. */
const tested = ref<{ url: string; error: string | null } | null>(null);
watch(() => [props.hook, sv.curRepo], () => (tested.value = null));
const shown = computed(() => (editing.value ? notify.value.url : maskUrl(notify.value.url)));
const down = computed(() => {
  if (!notify.value.enabled) return null;
  if (tested.value && tested.value.url === notify.value.url) return tested.value.error === null ? null : { title: t("测试推送失败"), error: tested.value.error };
  const last = h.formOf(props.hook)?.last_notify;
  const saved = (h.formOf(props.hook)?.config as { notify?: HookNotify } | null)?.notify?.url;
  return last && !last.ok && saved === notify.value.url ? { title: t("上一次推送失败（{time}）", { time: last.time.replace("T", " ").slice(0, 16) }), error: last.error ?? "" } : null;
});
/** Show the whole address before the caret is used: a later re-render would move it, or append what is typed. */
let pointer = false as boolean;
function reveal(e: FocusEvent) {
  editing.value = true;
  const el = e.target as HTMLInputElement;
  el.value = notify.value.url;
  // Reached by keyboard: all selected, so typing replaces the address. A click places the caret itself.
  if (!pointer) el.select();
}
async function test() {
  const url = notify.value.url.trim();
  const key = `${sv.nodeId}\n${sv.curRepo}`;
  testing.value = true;
  let error: string | null;
  try {
    const r = await api.hookNotifyTest(sv.nodeId, sv.curRepo ?? "", url);
    error = r.ok ? null : (r.error ?? "");
  } catch (e) {
    error = sv.noteErr(e);
  } finally {
    testing.value = false;
  }
  if (key !== `${sv.nodeId}\n${sv.curRepo}`) return;
  tested.value = { url: notify.value.url, error: error === null ? null : hideUrl(error, url) };
  if (error === null) pod.result({ id: "srv-hook-notify", wcPath: null, title: () => t("测试消息已发送"), ttl: 4000 });
}
const valid = computed(() => /^https?:\/\/\S+$/i.test(notify.value.url.trim()));
</script>

<template>
  <section class="hk-blk" data-block="notify">
    <div class="hk-blk-h">
      <span class="hk-blk-t"><Bell class="ic sm" />{{ title }}</span>
      <Toggle :on="notify.enabled" :label="title" @toggle="notify.enabled = !notify.enabled" />
    </div>
    <div class="hk-blk-b">
      <div class="hk-field">
        <span class="hk-label">{{ t("群机器人地址（Webhook）") }}<small>{{ safe }}</small></span>
        <span class="hk-row">
          <input
            class="input mono hk-grow"
            type="text"
            spellcheck="false"
            autocomplete="off"
            placeholder="https://..."
            :value="shown"
            :disabled="!notify.enabled"
            :aria-label="t('群机器人地址')"
            @pointerdown="pointer = true"
            @focus="reveal"
            @blur="((editing = false), (pointer = false))"
            @input="editing && (notify.url = ($event.target as HTMLInputElement).value)"
          />
          <Btn variant="out" size="sm" :disabled="!notify.enabled || !valid" :loading="testing" @click="test">{{ t("测试推送") }}</Btn>
        </span>
      </div>
      <Banner v-if="down" tone="warn" :title="t('群机器人地址当前不通')">
        {{ down.title }}{{ down.error ? t("：{detail}", { detail: down.error }) : "" }}
        <template #acts><Btn variant="out" size="xs" :disabled="!valid" :loading="testing" @click="test">{{ t("重新测试") }}</Btn></template>
      </Banner>
      <p class="hk-fine">{{ t("由仓库所在的机器发送。") }}</p>
    </div>
  </section>
</template>
