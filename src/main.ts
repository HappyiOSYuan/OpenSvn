// First: the language is set before any module looks at it.
import { initLang } from "./i18n";
import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import router from "./router";
import { boot } from "./boot";
import { useUpdaterStore } from "./stores/updater";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/global.css";
import "./styles/pages.css";
import "./styles/conflict.css";
import "./styles/precommit.css";
import "./styles/shell.css";
import "./styles/ui.css";
import "./styles/server.css";
import "./styles/access.css";
import "./styles/people.css";
import { initRenderPrefs } from "./theme";
import "./splash";

/** End the launch splash. Safe to call more than once. */
function endSplash() {
  window.__osSplashDone?.();
}

async function start() {
  try {
    initRenderPrefs();
    const pinia = createPinia();
    const app = createApp(App).use(pinia).use(router);
    // Demo mode (npm run dev:mock): stripped from production builds by the constant condition below.
    const mock = import.meta.env.MODE === "mock" ? await import("./mock") : null;
    mock?.installMock();
    // The demo bridge only exists from here on.
    if (mock) initLang();
    app.mount("#app");
    void useUpdaterStore(pinia).init();
    if (mock) {
      await mock.runScenario(router);
    } else {
      await boot(router);
    }
  } finally {
    // Demo mode only: tells the screenshot runner (scripts/visual-runner.mjs) the scenario has been set up.
    if (import.meta.env.MODE === "mock") document.documentElement.dataset.mockReady = "1";
    // First screen is ready (or the core failed): hand over on the next painted frame.
    requestAnimationFrame(() => requestAnimationFrame(endSplash));
  }
}

void start();
