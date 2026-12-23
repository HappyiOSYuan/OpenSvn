<script setup lang="ts">
import { Users } from "lucide-vue-next";
import { computed } from "vue";
import type { StartCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import Banner from "./Banner.vue";
import MessageField from "./MessageField.vue";
import PeriodsEditor from "./PeriodsEditor.vue";
import Principals from "./Principals.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const c = computed(() => h.drafts["start-commit"] as StartCommitCfg);
</script>

<template>
  <Banner>{{ t("准备提交前在客户端上传文件之前触发，此时服务器还不知道改了哪些目录。适合按账号和服务器时间控制什么时候可以提交。") }}</Banner>
  <section class="hk-blk">
    <div class="hk-blk-h">
      <span class="hk-blk-t"><Users class="ic sm" />{{ t("谁可以提交、什么时间可以提交") }}</span>
      <span class="hk-muted">{{ t("上传文件前生效，不涉及目录") }}</span>
    </div>
    <div class="hk-blk-b">
      <div class="hk-split">
        <Principals v-model="c.allowed" class="hk-box" :label="t('受限时段允许提交')" :picker="t('选择允许提交的人员与组')" />
        <Principals v-model="c.exceptions" class="hk-box" exception :label="t('例外名单')" :hint="t('不受限制')" :add="t('添加例外')" :picker="t('选择例外的人员与组')" />
      </div>
      <Banner v-if="!c.allowed.length" tone="warn">{{ t("允许名单是空的：受限时段内，除了例外名单里的人，没有人能提交。") }}</Banner>
      <PeriodsEditor v-model="c.periods" />
      <MessageField v-model="c.message" hook="start-commit" :label="t('准备提交前的拒绝文字')" />
    </div>
  </section>
</template>
