import { test } from "node:test";
import assert from "node:assert/strict";
import { firstRunSetting } from "./langFirstRun.ts";

test("an upgrade keeps Chinese", () => {
  for (const file of ["workspaces.json", "settings.json", "cmdlog.sqlite", "update-prefs.json", "notify-prefs.json"])
    assert.equal(firstRunSetting((name) => name === file), "zh", file);
});

test("a fresh install follows the system, whatever Electron itself has written", () => {
  assert.equal(firstRunSetting((name) => ["Preferences", "Local State", "Cache"].includes(name)), "system");
  assert.equal(firstRunSetting(() => false), "system");
});
