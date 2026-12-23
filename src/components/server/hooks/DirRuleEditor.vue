<script setup lang="ts">
import { ArrowLeft } from "lucide-vue-next";
import { computed } from "vue";
import type { HookDirRule, PreCommitCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import { useServerStore } from "../../../stores/server";
import { offHours } from "../../../utils/hookForm";
import Btn from "../../ui/Btn.vue";
import Banner from "./Banner.vue";
import MessageField from "./MessageField.vue";
import PeriodsEditor from "./PeriodsEditor.vue";
import Principals from "./Principals.vue";
import { t } from "../../../i18n";

/** One directory rule, flat: name and folder, who, when, the text. */
const props = defineProps<{ rule: HookDirRule }>();
const h = useHooksStore();
const sv = useServerStore();
const r = computed(() => props.rule);
const count = computed(() => (h.drafts["pre-commit"] as PreCommitCfg).dirs.length);
const noAccounts = computed(() => !!h.forms && !h.forms.users.length && !h.forms.groups.length);
</script>

<template>
 <div class="hk-rule">
  <div class="hk-subnav">
    <Btn variant="ghost" size="xs" @click="h.rule = ''"><ArrowLeft class="ic sm" />{{ t("返回目录规则列表（共 {n} 条）", { n: count }) }}</Btn>
    <span class="hk-row">
      <Btn variant="out" size="xs" @click="r.periods = offHours()">{{ t("填入非工作时段模板") }}</Btn>
      <span class="hk-muted hk-wide">{{ t("改完后点右上角「应用改动」生效") }}</span>
    </span>
  </div>
  <div class="hk-flat">
    <slot />
    <div class="hk-name-path">
      <label class="hk-field">
        <span class="hk-label">{{ t("规则名称") }}</span>
        <input v-model="r.name" class="input" type="text" maxlength="80" :placeholder="t('例如：发布分支非工作时间保护')" />
      </label>
      <div class="hk-field">
        <span class="hk-label"><span>{{ t("受保护目录") }}</span><label class="hk-check"><input v-model="r.recursive" type="checkbox" />{{ t("含所有子目录") }}</label></span>
        <input v-model="r.path" class="input mono" type="text" spellcheck="false" :title="r.path" :aria-label="t('受保护目录')" />
      </div>
    </div>
    <div class="hk-sect">
      <Banner v-if="noAccounts" tone="warn" :title="t('这个仓库还没有账号')">
        {{ t("请先前往「用户与权限」创建仓库账号或分组，之后即可在这里指定允许成员和例外名单。") }}
        <template #acts><Btn variant="primary" size="sm" @click="sv.tab = 'acl'">{{ t("去创建账号") }}</Btn></template>
      </Banner>
      <template v-else>
        <div class="hk-split">
          <Principals v-model="r.allowed" class="hk-box" :max="4" :label="t('允许提交（{n}）', { n: r.allowed.length })" :picker="t('选择允许提交的人员与组')" />
          <Principals v-model="r.exceptions" class="hk-box" exception :max="4" :label="t('例外名单')" :hint="t('不受限制')" :add="t('添加例外')" :picker="t('选择例外的人员与组')" />
        </div>
        <Banner v-if="!r.allowed.length" tone="warn">{{ t("允许名单是空的：受限时段内，除了例外名单里的人，没有人能提交到这个目录。") }}</Banner>
      </template>
    </div>
    <PeriodsEditor v-model="r.periods" />
    <MessageField v-model="r.message" hook="pre-commit" :label="t('目录规则的拒绝文字')" :note="t('{n} 字，原样显示在对方客户端', { n: r.message.length })" />
  </div>
 </div>
</template>
