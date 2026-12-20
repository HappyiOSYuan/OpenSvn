<script setup lang="ts">
import { useFilesStore } from "../../stores/files";
import BreakDialog from "./dialogs/BreakDialog.vue";
import DeleteDialog from "./dialogs/DeleteDialog.vue";
import IgnoreDialog from "./dialogs/IgnoreDialog.vue";
import LockDialog from "./dialogs/LockDialog.vue";
import MoveDialog from "./dialogs/MoveDialog.vue";
import PairDialog from "./dialogs/PairDialog.vue";
import UnignoreDialog from "./dialogs/UnignoreDialog.vue";
import ExcludeDialog from "./dialogs/ExcludeDialog.vue";
import FetchDialog from "./dialogs/FetchDialog.vue";
import WcCopyDialog from "./dialogs/WcCopyDialog.vue";

/** The dialogs of the "all files" view; one at a time, chosen by the store. */
defineProps<{ wc: string }>();
const files = useFilesStore();
</script>

<template>
  <template v-if="files.dialog">
    <LockDialog v-if="files.dialog.kind === 'lock'" :key="'l'" :wc="wc" :targets="files.dialog.targets" />
    <BreakDialog v-else-if="files.dialog.kind === 'break'" :key="'b'" :wc="wc" :path="files.dialog.path" :info="files.dialog.info" />
    <IgnoreDialog v-else-if="files.dialog.kind === 'ignore'" :key="'i'" :wc="wc" :targets="files.dialog.targets" :mode="files.dialog.mode" />
    <UnignoreDialog v-else-if="files.dialog.kind === 'unignore'" :key="'u'" :wc="wc" :path="files.dialog.path" />
    <MoveDialog v-else-if="files.dialog.kind === 'move'" :key="'m'" :wc="wc" :sources="files.dialog.sources" :dest="files.dialog.dest" />
    <DeleteDialog v-else-if="files.dialog.kind === 'delete'" :key="'d'" :wc="wc" :targets="files.dialog.targets" />
    <PairDialog v-else-if="files.dialog.kind === 'pair'" :key="'p'" :wc="wc" :missing="files.dialog.missing" />
    <ExcludeDialog v-else-if="files.dialog.kind === 'exclude'" :key="'x'" :wc="wc" :path="files.dialog.path" />
    <FetchDialog v-else-if="files.dialog.kind === 'fetch'" :key="'f'" :wc="wc" :path="files.dialog.path" />
    <WcCopyDialog v-else-if="files.dialog.kind === 'wccopy'" :key="'c'" :wc="wc" :path="files.dialog.path" />
  </template>
</template>
