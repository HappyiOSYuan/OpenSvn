// The translation function and the formatters (node --test).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { resolveLang, setLang, t } from "../src/i18n/core.ts";
import { agoText, clauses, listText, monthDay, relativeDateTime } from "../src/i18n/format.ts";
import { mergeTables } from "../src/locales/en/merge.ts";

afterEach(() => setLang("zh"));

test("the system setting is Chinese only for a Chinese system", () => {
  assert.equal(resolveLang("system", "zh-Hant-TW"), "zh");
  assert.equal(resolveLang("system", "ja-JP"), "en");
  assert.equal(resolveLang("zh", "en-US"), "zh");
  assert.equal(resolveLang("en", "zh-CN"), "en");
});

test("Chinese is the key; a context is never shown", () => {
  assert.equal(t("{n} 天前", { n: 1 }), "1 天前");
  assert.equal(t("关", { ctx: "switch" }), "关");
});

test("English fills placeholders and picks the plural", () => {
  setLang("en");
  assert.equal(t("{n} 天前", { n: 1 }), "1 day ago");
  assert.equal(t("{n} 天前", { n: 2 }), "2 days ago");
  assert.equal(t("关", { ctx: "switch" }), "Off");
  assert.equal(t("没有这一句"), "没有这一句");
});

test("dates and lists follow the language", () => {
  const now = new Date(2026, 11, 22, 12, 0);
  const iso = new Date(2026, 11, 15, 9, 5).toISOString();
  assert.equal(relativeDateTime(iso, now), "12月15日 09:05");
  assert.equal(listText(["甲", "乙"]), "甲、乙");
  assert.equal(clauses(["a", "b"]), "a，b");
  setLang("en");
  assert.equal(relativeDateTime(iso, now), "Dec 15, 09:05");
  assert.equal(monthDay(new Date(2025, 0, 2), now), "Jan 2, 2025");
  assert.equal(listText(["a", "b"]), "a, b");
  assert.equal(agoText(new Date(now.getTime() - 3 * 3600_000).toISOString(), now.getTime()), "3 hours ago");
});

test("the same key with two translations is refused", () => {
  assert.deepEqual(mergeTables([{ 甲: "a" }, { 甲: "a" }]), { 甲: "a" });
  assert.throws(() => mergeTables([{ 甲: "a" }, { 甲: "b" }]));
});
