<script setup lang="ts">
import AuthDialog from "./AuthDialog.vue";
import CertDialog from "./CertDialog.vue";
import CheckoutDialog from "./CheckoutDialog.vue";
import ContextMenu from "../ui/ContextMenu.vue";
import BranchHost from "../branch/BranchHost.vue";
import RevHost from "../rev/RevHost.vue";
import PatchHost from "../patch/PatchHost.vue";
import ServerDialogs from "../server/ServerDialogs.vue";
import RepoDialogs from "../repo/RepoDialogs.vue";
</script>

<template>
  <CheckoutDialog />
  <AuthDialog />
  <CertDialog />
  <ContextMenu />
  <BranchHost />
  <RevHost />
  <PatchHost />
  <ServerDialogs />
  <RepoDialogs />
</template>
