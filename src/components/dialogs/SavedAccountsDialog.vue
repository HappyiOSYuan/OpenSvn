<script setup lang="ts">
import { KeyRound } from "lucide-vue-next";
import { reactive, ref, watch } from "vue";
import { svnAuthRemove, toCommandError } from "../../api/svn";
import type { SavedAccount } from "../../api/types";
import Btn from "../ui/Btn.vue";
import Dialog from "../ui/Dialog.vue";
import { t } from "../../i18n";
import "../../styles/settings.css";

const props = defineProps<{ open: boolean; accounts: SavedAccount[] }>();
const emit = defineEmits<{ close: []; removed: [account: SavedAccount] }>();

const keyOf = (a: SavedAccount) => a.realm + "\n" + a.username;
const rows = ref<SavedAccount[]>([]);
const confirming = ref("");
const busy = ref(false);
const errors = reactive<Record<string, string>>({});
const gone = reactive<Record<string, boolean>>({});

watch(
  () => props.open,
  (o) => {
    if (!o) return;
    rows.value = [...props.accounts];
    confirming.value = "";
    for (const k of Object.keys(errors)) delete errors[k];
    for (const k of Object.keys(gone)) delete gone[k];
  },
  { immediate: true },
);

function cacheNote(a: SavedAccount): string {
  switch (a.password_cache) {
    case "keychain":
      return t("密码保存在系统钥匙串");
    case "wincrypt":
      return t("密码保存在 Windows 凭据加密");
    case "simple":
      return t("密码以明文保存在 svn 配置目录");
    default:
      return "";
  }
}

async function remove(a: SavedAccount) {
  const k = keyOf(a);
  busy.value = true;
  delete errors[k];
  try {
    await svnAuthRemove(a.realm, a.username);
    confirming.value = "";
    const reduce = document.documentElement.classList.contains("rm");
    gone[k] = true;
    setTimeout(
      () => {
        rows.value = rows.value.filter((x) => keyOf(x) !== k);
        emit("removed", a);
      },
      reduce ? 0 : 200,
    );
  } catch (e) {
    errors[k] = toCommandError(e).message;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog :open="open" :title="t('已保存的登录信息')" :width="480" :icon="KeyRound" @close="emit('close')">
    <div v-if="rows.length === 0" class="sa-list"><div class="sa-empty">{{ t("没有保存的登录信息") }}</div></div>
    <div v-else class="sa-list">
      <div v-for="a in rows" :key="keyOf(a)" :class="['sa-item', { gone: gone[keyOf(a)] }]">
        <div class="sa-in">
          <div class="sa-row">
            <div class="sa-main">
              <div class="sa-srv mono trunc selectable" :title="a.realm">{{ a.server }}</div>
              <div v-if="confirming === keyOf(a)" class="sa-confirm">{{ t("清除后下次连接要重新输入密码") }}</div>
              <div v-else class="sa-user">
                <span class="st-acc-name selectable">{{ a.username }}</span>
                <span v-if="cacheNote(a)" class="st-sub st-acc-note">{{ cacheNote(a) }}</span>
              </div>
              <pre v-if="errors[keyOf(a)]" class="st-err selectable">{{ errors[keyOf(a)] }}</pre>
            </div>
            <div v-if="confirming === keyOf(a)" class="sa-act">
              <Btn variant="out" size="sm" :disabled="busy" @click="confirming = ''">{{ t("取消") }}</Btn>
              <Btn variant="red" size="sm" :disabled="busy" @click="remove(a)">{{ t("清除") }}</Btn>
            </div>
            <Btn v-else class="acc-clear" variant="out" size="sm" @click="confirming = keyOf(a)">{{ t("清除") }}</Btn>
          </div>
        </div>
      </div>
    </div>
    <template #footer>
      <Btn variant="primary" @click="emit('close')">{{ t("完成") }}</Btn>
    </template>
  </Dialog>
</template>
