<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import DialogHost from "./components/dialogs/DialogHost.vue";
import SideBar from "./components/layout/SideBar.vue";

const route = useRoute();
const bare = computed(() => route.meta.bare === true);
const mock = import.meta.env.MODE === "mock";

// Below 1100px the sidebar collapses to a 56px icon rail (960x600 minimum window).
const mq = window.matchMedia("(max-width: 1099px)");
const rail = ref(mq.matches);
const onMq = () => (rail.value = mq.matches);
onMounted(() => mq.addEventListener("change", onMq));
onBeforeUnmount(() => mq.removeEventListener("change", onMq));
</script>

<template>
  <div :class="['app', { mock, small: rail }]">
    <div v-if="mock" class="desk"><i class="b1" /><i class="b2" /><i class="b3" /></div>
    <router-view v-if="bare" />
    <template v-else>
      <SideBar :rail="rail" />
      <main class="canvas">
        <router-view />
      </main>
    </template>
    <DialogHost />
  </div>
</template>
