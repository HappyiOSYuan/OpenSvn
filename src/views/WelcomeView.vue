<script setup lang="ts">
import { t } from "../i18n";
import { CircleAlert, Download, FolderGit2, FolderOpen } from "lucide-vue-next";
import { ref } from "vue";
import { useRouter } from "vue-router";
import { openDialog as open } from "../api/bridge";
import { toCommandError } from "../api/svn";
import Btn from "../components/ui/Btn.vue";
import { useToastStore } from "../stores/toast";
import { useUiStore } from "../stores/ui";
import { useWorkspaceStore } from "../stores/workspace";
import "../styles/setup.css";

const router = useRouter();
const ui = useUiStore();
const ws = useWorkspaceStore();
const toast = useToastStore();

/** 选的文件夹不是工作副本时，在按钮下面给出红提示（路径 + 原因）。 */
const notWc = ref<string | null>(null);

async function openWc() {
  const picked = await open({ directory: true, multiple: false, title: t("选择工作副本目录") });
  if (typeof picked !== "string") return;
  notWc.value = null;
  try {
    await ws.add(picked);
  } catch (e) {
    const err = toCommandError(e);
    if (err.kind === "not_working_copy") notWc.value = picked;
    else toast.error(err.message);
    return;
  }
  await router.push("/workspace");
}
</script>

<template>
  <div class="wl-page">
    <div class="canvas-drag" />
    <div class="wl-in">
      <div class="wl-lens"><span class="wl-lens-ic"><FolderGit2 /></span></div>
      <h1>{{ t("把第一个仓库检出到这台电脑") }}</h1>
      <p>{{ t("检出后，修改、提交、更新和解决冲突都在这里完成。已经有工作副本的话，直接打开它。") }}</p>
      <div class="wl-btns">
        <Btn variant="primary" size="big" @click="ui.openCheckout()"><Download class="ic inv" />{{ t("检出仓库") }}</Btn>
        <Btn variant="out" size="big" @click="openWc"><FolderOpen class="ic" />{{ t("打开本地工作副本") }}</Btn>
      </div>
      <div v-if="notWc" class="wl-err">
        <div class="note red" role="alert">
          <CircleAlert class="ic" />
          <span>
            <b>{{ t("选择的文件夹不是 svn 工作副本") }}</b>
            <span class="wl-path">{{ notWc }}</span>
            <span class="wl-why">{{ t("里面没有 .svn 目录。如果它是从服务器导出的，要用「检出仓库」重新取一份。") }}</span>
          </span>
        </div>
      </div>
    </div>
  </div>
</template>
