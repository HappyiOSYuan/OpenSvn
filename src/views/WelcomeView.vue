<script setup lang="ts">
import { Download, FolderOpen } from "lucide-vue-next";
import { useRouter } from "vue-router";
import appIcon from "../assets/app-icon.png";
import { openWorkspaceDialog } from "../actions";
import { useUiStore } from "../stores/ui";

const router = useRouter();
const ui = useUiStore();
</script>

<template>
  <div class="welcome-wrap">
    <div class="canvas-drag" />
    <div class="welcome-box">
      <img class="app-logo app-icon-img" :src="appIcon" alt="" />
      <div class="welcome-title">欢迎使用 OpenSvn</div>
      <div class="welcome-sub">打开本地已有的工作副本，或从服务器检出新仓库。</div>
      <div class="entry-grid">
        <button type="button" class="entry-card primary-entry" @click="openWorkspaceDialog(router)">
          <div class="entry-icon"><FolderOpen class="ic inv" /></div>
          <div>
            <div class="entry-title">打开工作副本</div>
            <div class="entry-desc">选择本地已有的工作副本目录</div>
          </div>
        </button>
        <button type="button" class="entry-card" @click="ui.openCheckout()">
          <div class="entry-icon"><Download class="ic" /></div>
          <div>
            <div class="entry-title">检出仓库</div>
            <div class="entry-desc">从服务器检出新的工作副本</div>
          </div>
        </button>
      </div>
    </div>
  </div>
</template>
