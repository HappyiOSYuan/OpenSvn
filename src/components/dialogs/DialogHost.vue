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
import ClientCertDialog from "../access/ClientCertDialog.vue";
import SshReasonDialog from "../access/SshReasonDialog.vue";
import IssueWarnDialog from "../access/IssueWarnDialog.vue";
import IssueTip from "../access/IssueTip.vue";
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
  <ClientCertDialog />
  <SshReasonDialog />
  <IssueWarnDialog />
  <IssueTip />
</template>
