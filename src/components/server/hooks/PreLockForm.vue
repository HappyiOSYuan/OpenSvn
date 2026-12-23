<script setup lang="ts">
import { CircleAlert, Lock, Plus, X } from "lucide-vue-next";
import { computed, nextTick, ref, watch } from "vue";
import type { PreLockCfg } from "../../../api/types";
import { useHooksStore } from "../../../stores/hooks";
import Btn from "../../ui/Btn.vue";
import MessageField from "./MessageField.vue";
import Principals from "./Principals.vue";
import Toggle from "./Toggle.vue";
import { t } from "../../../i18n";

const h = useHooksStore();
const c = computed(() => h.drafts["pre-lock"] as PreLockCfg);

/** The inline "add a folder / a type" box. */
const adding = ref<"" | "path" | "ext">("");
const text = ref("");
const error = ref("");
const box = ref<HTMLElement | null>(null);
watch(text, () => (error.value = ""));
async function start(kind: "path" | "ext") {
  adding.value = kind;
  text.value = "";
  error.value = "";
  await nextTick();
  box.value?.querySelector("input")?.focus({ preventScroll: true });
}
const cancel = () => ((adding.value = ""), (error.value = ""));
function confirm() {
  let v = text.value.trim();
  if (adding.value === "path") {
    if (!v.startsWith("/")) return (error.value = t("目录要以 / 开头，例如 /design"));
    if (/(^|\/)\.\.?(\/|$)/.test(v) || v.includes("//")) return (error.value = t("目录里不能有 . 、.. 或连续的 /"));
    if (v.length > 1) v = v.replace(/\/+$/, "");
    if (!c.value.paths.includes(v)) c.value.paths.push(v);
  } else {
    v = v.replace(/^\*?\./, "").toLowerCase();
    if (!/^[a-z0-9._+~-]{1,32}$/.test(v)) return (error.value = t("扩展名只能是英文字母、数字和 . _ + - ~，最多 32 个字符，例如 .psd"));
    if (!c.value.extensions.includes(v)) c.value.extensions.push(v);
  }
  cancel();
}
const LISTS = computed(() => [
  { kind: "path" as const, key: "paths" as const, label: t("目录："), add: t("添加目录"), input: t("输入允许锁定的目录"), hint: t("例如 /design"), show: (v: string) => v },
  { kind: "ext" as const, key: "extensions" as const, label: t("扩展名："), add: t("添加类型"), input: t("输入允许锁定的文件类型"), hint: t("例如 .docx"), show: (v: string) => `.${v}` },
]);
</script>

<template>
  <section class="hk-blk">
    <div class="hk-blk-h"><span class="hk-blk-t"><Lock class="ic sm" />{{ t("文件锁定控制") }}</span></div>
    <div class="hk-blk-b">
      <Principals v-model="c.allowed" :label="t('谁可以锁定文件')" :empty="t('所有人')" :picker="t('选择可以锁定文件的人员与组')" />
      <div ref="box" class="hk-sect">
        <div class="hk-sec-h">
          <span class="hk-sec-t">{{ t("只允许锁这些目录或文件类型") }}</span>
          <span class="hk-muted">{{ t("都留空表示所有文件都可以锁；两个都填时要同时满足") }}</span>
        </div>
        <div v-for="l in LISTS" :key="l.kind" class="hk-chips" :data-list="l.key">
          <span class="hk-muted">{{ l.label }}</span>
          <span v-for="v in c[l.key]" :key="v" class="hk-who"><span class="hk-who-n">{{ l.show(v) }}</span><button type="button" :aria-label="t('移除 {name}', { name: l.show(v) })" :title="t('移除')" @click="c[l.key] = c[l.key].filter((x) => x !== v)"><X /></button></span>
          <span v-if="adding === l.kind" class="hk-inline-add">
            <input v-model="text" class="input mono" type="text" spellcheck="false" :placeholder="l.hint" :aria-label="l.input" :aria-invalid="!!error" @keydown.enter.prevent="confirm" @keydown.esc.stop="cancel" />
            <Btn variant="primary" size="xs" @click="confirm">{{ t("确认") }}</Btn>
            <Btn variant="ghost" size="xs" @click="cancel">{{ t("取消") }}</Btn>
          </span>
          <button v-else type="button" class="hk-who is-add" @click="start(l.kind)"><Plus />{{ l.add }}</button>
          <span v-if="adding === l.kind && error" class="hk-field-err" role="alert"><CircleAlert />{{ error }}</span>
        </div>
      </div>
      <div class="hk-sect">
        <div class="hk-switch-row">
          <span><b>{{ t("禁止强行抢走别人的锁") }}</b><span>{{ t("开启后，文件已被别人锁定时不能强行加锁覆盖，只有下面例外名单里的人可以接管") }}</span></span>
          <Toggle :on="c.forbid_steal" :label="t('禁止强行抢走别人的锁')" @toggle="c.forbid_steal = !c.forbid_steal" />
        </div>
        <Principals v-if="c.forbid_steal" v-model="c.steal_exceptions" exception :label="t('允许强行接管的例外名单')" :add="t('添加例外')" :picker="t('选择可以强行接管锁的人员与组')" />
      </div>
      <MessageField v-model="c.message" :label="t('锁定文件前的拒绝文字')" />
    </div>
  </section>
</template>
