<script setup lang="ts">
import { t } from "../../i18n";
import { CircleAlert, Eye, EyeOff, Info, Lock } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import Btn from "../ui/Btn.vue";
import Checkbox from "../ui/Checkbox.vue";
import Dialog from "../ui/Dialog.vue";
import { svnAuthRemove, toCommandError } from "../../api/svn";
import { useUiStore } from "../../stores/ui";
import "../../styles/setup.css";

const ui = useUiStore();
const show = ref(false);
const canSubmit = computed(() => ui.auth.username.trim() !== "" && ui.auth.password !== "");
const isMac = /Mac/i.test(navigator.platform) || /Mac OS/i.test(navigator.userAgent);
const rememberNote = computed(() => (isMac ? t("由 svn 保存在这台电脑的钥匙串里") : t("由 svn 保存在这台电脑上")));

const cleared = ref(false);
const clearError = ref("");
const clearBusy = ref(false);

watch(
  () => ui.auth.open,
  (o) => {
    if (o) {
      show.value = false;
      cleared.value = false;
      clearError.value = "";
    }
  },
);

async function clearSaved() {
  clearBusy.value = true;
  clearError.value = "";
  try {
    await svnAuthRemove(ui.auth.realm, ui.auth.savedUser);
    cleared.value = true;
  } catch (e) {
    clearError.value = toCommandError(e).message;
  } finally {
    clearBusy.value = false;
  }
}

function submit() {
  if (canSubmit.value) ui.submitAuth();
}
</script>

<template>
  <!-- 必须选：点遮罩不关，只能登录或取消 -->
  <Dialog :open="ui.auth.open" :title="t('需要登录')" :width="440" :icon="Lock" :backdrop-close="false" @close="ui.cancelAuth()">
    <form class="dg-form" @submit.prevent="submit">
      <div class="dg-kv">
        <div><span class="k">{{ t('服务器') }}</span><span class="v mono">{{ ui.auth.server || "—" }}</span></div>
        <div><span class="k">{{ t('认证域') }}</span><span class="v">{{ ui.auth.realm || "—" }}</span></div>
      </div>
      <div v-if="ui.auth.savedUser" class="note info" role="status">
        <Info class="ic" />
        <span v-if="cleared">{{ t('已清除。输入新密码登录；勾选「记住密码」会重新保存。') }}</span>
        <span v-else>
          {{ t('这台电脑为 {user} 保存的密码被服务器拒绝了，可能密码已经改过。', { user: ui.auth.savedUser }) }}
          <button type="button" class="link-btn" :disabled="clearBusy" @click="clearSaved">{{ t('清除保存的密码') }}</button>
          <span v-if="clearError" class="auth-clear-err selectable">{{ clearError }}</span>
        </span>
      </div>
      <div v-if="ui.auth.error" class="note red" role="alert" style="margin-bottom: 0"><CircleAlert class="ic" /><span>{{ ui.auth.error }}</span></div>
      <div class="field">
        <label class="label" for="auth-user">{{ t('用户名') }}</label>
        <input
          id="auth-user"
          v-model="ui.auth.username"
          class="input"
          type="text"
          autocomplete="username"
          autocapitalize="off"
          spellcheck="false"
          :data-autofocus="ui.auth.username === '' ? '' : undefined"
          @keydown.enter.prevent="submit"
        />
      </div>
      <div class="field">
        <label class="label" for="auth-pass">{{ t('密码') }}</label>
        <div :class="['input', 'has-btn', { err: ui.auth.error }]">
          <input
            id="auth-pass"
            v-model="ui.auth.password"
            class="input-inner"
            :type="show ? 'text' : 'password'"
            autocomplete="current-password"
            :data-autofocus="ui.auth.username !== '' ? '' : undefined"
            @keydown.enter.prevent="submit"
          />
          <button type="button" class="input-btn" :aria-label="show ? t('隐藏密码') : t('显示密码')" @click="show = !show">
            <EyeOff v-if="show" class="ic sm" /><Eye v-else class="ic sm" />
          </button>
        </div>
      </div>
      <div class="dg-remember">
        <Checkbox v-model="ui.auth.remember" :label="t('记住密码')" />
        <span class="sub">{{ rememberNote }}</span>
      </div>
    </form>
    <template #footer>
      <Btn variant="out" @click="ui.cancelAuth()">{{ t('取消') }}</Btn>
      <Btn variant="primary" :disabled="!canSubmit" @click="submit">{{ t('登录') }}</Btn>
    </template>
  </Dialog>
</template>
