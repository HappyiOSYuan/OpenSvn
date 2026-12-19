<script setup lang="ts">
import AuthDialog from "./AuthDialog.vue";
import CertDialog from "./CertDialog.vue";
import CheckoutDialog from "./CheckoutDialog.vue";
import ContextMenu from "../ui/ContextMenu.vue";
import BranchHost from "../branch/BranchHost.vue";
import ServerDialogs from "../server/ServerDialogs.vue";
</script>

<template>
  <CheckoutDialog />
  <AuthDialog />
  <CertDialog />
  <ContextMenu />
  <BranchHost />
  <ServerDialogs />
</template>
