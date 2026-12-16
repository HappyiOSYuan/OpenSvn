<script setup lang="ts">
import { Check, Eye, EyeOff } from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { useUiStore } from "../../stores/ui";

const ui = useUiStore();
const show = ref(false);
const canSubmit = computed(() => ui.auth.username.trim() !== "" && ui.auth.password !== "");

watch(
  () => ui.auth.open,
  (o) => {
    if (o) show.value = false;
  },
);

function submit() {
  if (canSubmit.value) ui.submitAuth();
}
</script>

<template>
  <Dialog :open="ui.auth.open" title="需要登录" size="sm" @close="ui.cancelAuth()">
    <form class="form-contents" @submit.prevent="submit">
    <div class="kv-box">
      <div class="kv-row"><span class="kv-k">服务器</span><span class="kv-v mono">{{ ui.auth.server || "—" }}</span></div>
      <div class="kv-row"><span class="kv-k">认证域</span><span class="kv-v mono">{{ ui.auth.realm || "—" }}</span></div>
    </div>
    <div class="field">
      <label class="label" for="auth-user">用户名</label>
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
      <label class="label" for="auth-pass">密码</label>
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
        <button type="button" class="input-btn" :aria-label="show ? '隐藏密码' : '显示密码'" @click="show = !show">
          <EyeOff v-if="show" class="ic sm" /><Eye v-else class="ic sm" />
        </button>
      </div>
      <div v-if="ui.auth.error" class="field-err">{{ ui.auth.error }}</div>
    </div>
    <button type="button" class="check-row" role="checkbox" :aria-checked="ui.auth.remember" @click="ui.auth.remember = !ui.auth.remember">
      <span :class="['cb', { on: ui.auth.remember }]"><Check v-if="ui.auth.remember" class="ic inv xs" /></span>
      <span>记住密码</span>
    </button>
    </form>
    <template #footer>
      <Btn @click="ui.cancelAuth()">取消</Btn>
      <Btn variant="primary" :disabled="!canSubmit" @click="submit">登录</Btn>
    </template>
  </Dialog>
</template>
