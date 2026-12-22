<script setup lang="ts">
import { t } from "../../i18n";
import { FileInput } from "lucide-vue-next";
import { onBeforeUnmount, onMounted } from "vue";
import { useRouter } from "vue-router";
import { usePatchStore } from "../../stores/patch";
import { useWorkspaceStore } from "../../stores/workspace";
import "../../styles/diffplus.css";

/** 把补丁拖进窗口（任何页面）：整个窗口出现遮罩，松开后切到工作区并打开预览。 */
const pt = usePatchStore();
const ws = useWorkspaceStore();
const router = useRouter();
let depth = 0;
const hasFiles = (e: DragEvent) => router.currentRoute.value.name !== "repo" && !!e.dataTransfer && [...e.dataTransfer.types].includes("Files");

function enter(e: DragEvent) {
  if (!hasFiles(e) || !ws.currentPath) return;
  e.preventDefault();
  depth++;
  pt.dropping = true;
}
function over(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = ws.currentPath ? "copy" : "none";
}
function leave(e: DragEvent) {
  if (!hasFiles(e)) return;
  depth = Math.max(0, depth - 1);
  if (depth === 0) pt.dropping = false;
}
async function drop(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  depth = 0;
  pt.dropping = false;
  const f = e.dataTransfer?.files?.[0];
  if (!f || !ws.currentPath) return;
  const file = window.opensvn?.pathForFile?.(f) || f.name;
  if (router.currentRoute.value.name !== "workspace" && /\.(patch|diff)$/i.test(file)) await router.push({ name: "workspace" });
  await pt.dropped(file);
}
onMounted(() => {
  window.addEventListener("dragenter", enter);
  window.addEventListener("dragover", over);
  window.addEventListener("dragleave", leave);
  window.addEventListener("drop", drop);
});
onBeforeUnmount(() => {
  window.removeEventListener("dragenter", enter);
  window.removeEventListener("dragover", over);
  window.removeEventListener("dragleave", leave);
  window.removeEventListener("drop", drop);
});
</script>

<template>
  <Transition name="dpd">
    <div v-if="pt.dropping" class="dpd" aria-hidden="true">
      <div class="dpd-frame" />
      <div class="dpd-card">
        <FileInput class="ic" />
        <b>{{ t('松开，先预览这个补丁') }}</b>
        <span>{{ t('检查能不能打上，确认后才会改动文件。只接 .patch 和 .diff 文件') }}</span>
      </div>
    </div>
  </Transition>
</template>
