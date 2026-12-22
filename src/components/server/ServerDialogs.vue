<script setup lang="ts">
import BulkUsersDialog from "./BulkUsersDialog.vue";
import CopyPermsDialog from "./CopyPermsDialog.vue";
import NodeDialogs from "./NodeDialogs.vue";
import ReviewSheets from "./ReviewSheets.vue";
import SvcDialogs from "./SvcDialogs.vue";
import UserDialogs from "./UserDialogs.vue";
</script>

<template>
  <SvcDialogs />
  <UserDialogs />
  <NodeDialogs />
  <ReviewSheets />
  <BulkUsersDialog />
  <CopyPermsDialog />
</template>
