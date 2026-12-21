import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: ".",
  testMatch: /.*\.spec\.ts/,
  workers: 1,
  retries: 0,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [["list"], ["html", { outputFolder: "report/html", open: "never" }]],
  outputDir: "report/results",
  use: { screenshot: "only-on-failure", trace: "retain-on-failure" },
});
