<script setup lang="ts">
import { Pencil } from "lucide-vue-next";
import { computed, nextTick } from "vue";
import type { RevpropCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import Banner from "./Banner.vue";
import MessageField from "./MessageField.vue";
import Principals from "./Principals.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const c = computed(() => h.drafts["pre-revprop-change"] as RevpropCfg);
const OPTIONS = computed<[RevpropCfg["mode"], string, string][]>(() => [
  ["own", t("只允许修改自己提交的历史说明"), t("任何人都只能改自己提交的版本说明，不能改动别人的。")],
  ["listed", t("只允许指定的人或组修改"), t("只有下面名单里的成员可以修改任意版本的历史说明，其他人不可以。")],
  ["own_or_listed", t("允许改自己的，也允许指定的人或组改别人的"), t("成员可以修订自己的提交说明；指定的人或组可以帮别人修订。")],
]);
async function move(e: KeyboardEvent, i: number) {
  const next = (i + (e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : -1) + 3) % 3;
  c.value.mode = OPTIONS.value[next][0];
  const list = (e.currentTarget as HTMLElement).parentElement!;
  await nextTick();
  list.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
}
</script>

<template>
  <section class="hk-blk">
    <div class="hk-blk-h"><span class="hk-blk-t"><Pencil class="ic sm" />{{ t("谁可以修改历史提交说明") }}</span></div>
    <div class="hk-blk-b">
      <div class="hk-radios" role="radiogroup" :aria-label="t('修改历史说明的权限')">
        <div
          v-for="(o, i) in OPTIONS"
          :key="o[0]"
          role="radio"
          :tabindex="c.mode === o[0] ? 0 : -1"
          :aria-checked="c.mode === o[0]"
          :class="['hk-radio', { on: c.mode === o[0] }]"
          @click="c.mode = o[0]"
          @keydown.enter.prevent="c.mode = o[0]"
          @keydown.space.prevent="c.mode = o[0]"
          @keydown.down.right.up.left.prevent="move($event, i)"
        >
          <i aria-hidden="true" />
          <span><b>{{ o[1] }}</b><span>{{ o[2] }}</span></span>
        </div>
      </div>
      <Principals v-if="c.mode !== 'own'" v-model="c.allowed" class="hk-sect" :label="t('指定可以修改的人与组')" :picker="t('选择可以修改历史说明的人员与组')" />
      <Banner v-if="c.mode === 'listed' && !c.allowed.length" tone="warn">{{ t("名单是空的：没有人能修改历史提交说明。") }}</Banner>
      <MessageField v-model="c.message" :label="t('修改历史属性前的拒绝文字')" />
    </div>
  </section>
</template>
