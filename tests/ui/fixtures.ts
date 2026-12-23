import { test as base, expect, _electron, type ElectronApplication, type Page } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const dist = process.env.UITEST_DIST ?? path.resolve(here, "../../dist-uitest");

// Console errors that are known to be harmless. Keep every entry here with its reason.
const IGNORED_ERRORS: RegExp[] = [
  // (none yet)
];

interface Fixtures {
  openScenario: (name: string, extraQuery?: Record<string, string>) => Promise<Page>;
}

export const test = base.extend<Fixtures>({
  openScenario: async ({}, use) => {
    let app: ElectronApplication | null = null;
    const errors: string[] = [];
    await use(async (name, extraQuery = {}) => {
      // rm=1: no animations, so assertions never wait on a transition.
      const query = { scenario: name, rm: "1", ...extraQuery };
      app = await _electron.launch({
        // macOS asks "reopen windows?" after a crash of the test Electron and waits for a click: ignore the saved state.
        args: [path.join(here, "electron-main.cjs"), ...(process.platform === "darwin" ? ["-ApplePersistenceIgnoreState", "YES"] : [])],
        env: { ...process.env, UITEST_DIST: dist, UITEST_QUERY: JSON.stringify(query) },
      });
      const page = await app.firstWindow();
      page.on("console", (m) => {
        if (m.type() === "error" && !IGNORED_ERRORS.some((r) => r.test(m.text()))) errors.push(`console: ${m.text()}`);
      });
      page.on("pageerror", (e) => {
        if (!IGNORED_ERRORS.some((r) => r.test(e.message))) errors.push(`pageerror: ${e.message}`);
      });
      // Scenarios that wait forever on purpose (e.g. setup-checking) never set mockReady: after 5 s go on, the test asserts what it needs.
      await page.waitForFunction(() => document.documentElement.dataset.mockReady === "1", null, { timeout: 5_000 }).catch(() => {});
      return page;
    });
    await app?.close();
    expect(errors, "页面出现控制台错误").toEqual([]);
  },
});

export { expect };
