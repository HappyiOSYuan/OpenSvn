<script setup lang="ts">
import { LockOpen } from "lucide-vue-next";
import { computed } from "vue";
import type { PreUnlockCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import Banner from "./Banner.vue";
import MessageField from "./MessageField.vue";
import Principals from "./Principals.vue";
import Toggle from "./Toggle.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const c = computed(() => h.drafts["pre-unlock"] as PreUnlockCfg);
</script>

<template>
  <section class="hk-blk">
    <div class="hk-blk-h"><span class="hk-blk-t"><LockOpen class="ic sm" />{{ t("谁能解开别人的锁") }}</span></div>
    <div class="hk-blk-b">
      <div class="hk-switch-row">
        <span><b>{{ t("限制强行解开别人持有的文件锁") }}</b><span>{{ t("持锁人始终可以解开自己的锁；开启后，只有指定的人员或组可以强行解开别人的锁") }}</span></span>
        <Toggle :on="c.restrict" :label="t('限制强行解开别人的锁')" @toggle="c.restrict = !c.restrict" />
      </div>
      <template v-if="c.restrict">
        <Principals v-model="c.allowed" class="hk-sect" :label="t('允许解开别人锁的人员与组')" :picker="t('选择可以解开别人锁的人员与组')" />
        <Banner v-if="!c.allowed.length" tone="warn">{{ t("名单是空的：没有人能强行解开别人的锁。") }}</Banner>
        <MessageField v-model="c.message" :label="t('解锁文件前的拒绝文字')" />
      </template>
    </div>
  </section>
</template>
