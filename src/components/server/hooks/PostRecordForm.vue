<script setup lang="ts">
import { History, Lock, LockOpen, ScrollText } from "lucide-vue-next";
import { computed } from "vue";
import type { HookName, PostRevpropCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";
import Toggle from "./Toggle.vue";
import WebhookSection from "./WebhookSection.vue";
import { t } from "../../../i18n";

/** post-revprop-change, post-lock, post-unlock: keep a record, optionally tell the group. */
const props = defineProps<{ hook: "post-revprop-change" | "post-lock" | "post-unlock" }>();
const h = useHooksStore();
const c = computed(() => h.drafts[props.hook] as PostRevpropCfg);
const TEXT = computed(() => {
  const map: Partial<Record<HookName, { icon: unknown; title: string; sw: string; desc: string; notify: string; safe: string }>> = {
    "post-revprop-change": {
      icon: History,
      title: t("记录谁改了历史提交说明及原来的内容"),
      sw: t("开启历史修改记录"),
      desc: t("历史版本属性（如提交说明 svn:log）每被改一次，就追加一条记录，包括修改人、版本号和改之前的原文。"),
      notify: t("可选：同时推送到群机器人"),
      safe: t("地址不通不影响修改"),
    },
    "post-lock": {
      icon: Lock,
      title: t("记录文件锁定日志"),
      sw: t("开启锁定日志记录"),
      desc: t("文件锁定完成后记一条：谁、什么时间、锁了哪些文件。不会影响或阻断锁定。"),
      notify: t("可选：锁定后发送到群机器人"),
      safe: t("地址不通不影响锁定"),
    },
    "post-unlock": {
      icon: LockOpen,
      title: t("记录文件解锁日志"),
      sw: t("开启解锁日志记录"),
      desc: t("文件解锁完成后记一条：谁、什么时间、解开了哪些文件。不会影响或阻断解锁。"),
      notify: t("可选：解锁后发送到群机器人"),
      safe: t("地址不通不影响解锁"),
    },
  };
  return map[props.hook]!;
});
</script>

<template>
  <section class="hk-blk" data-block="log">
    <div class="hk-blk-h">
      <span class="hk-blk-t"><component :is="TEXT.icon" class="ic sm" />{{ TEXT.title }}</span>
      <Toggle :on="c.log" :label="TEXT.sw" @toggle="c.log = !c.log" />
    </div>
    <div class="hk-blk-b">
      <p class="hk-desc">{{ TEXT.desc }}</p>
      <div><Btn variant="out" size="sm" @click="h.dlg = { kind: 'log', hook }"><ScrollText class="ic sm" />{{ t("查看记录") }}</Btn></div>
    </div>
  </section>
  <WebhookSection v-model="c.notify" :key="hook" :hook="hook" :title="TEXT.notify" :safe="TEXT.safe" />
</template>
