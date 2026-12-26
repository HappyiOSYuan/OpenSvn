// The translation function and the formatters (node --test).
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { readText, resolveLang, setLang, setTracker, t } from "../src/i18n/core.ts";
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

test("a function text is worked out again in the other language", () => {
  const live = () => t("已复制路径");
  assert.equal(readText(live), "已复制路径");
  setLang("en");
  assert.equal(readText(live), "Path copied");
  setLang("zh");
  assert.equal(readText(live), "已复制路径");
});

test("a text built from other translations follows too", () => {
  const now = new Date(2026, 11, 22, 12, 0);
  const iso = new Date(2026, 11, 15, 9, 5).toISOString();
  const joined = () => clauses([t("撤销"), t("已复制路径")]);
  const when = () => relativeDateTime(iso, now);
  const nested = () => t("{action}，剩余 {n} 秒", { action: t("撤销"), n: 5 });
  const count = () => t("已复制 {n} 个路径", { n: 3 });
  setLang("en");
  assert.equal(readText(joined), "Undo, Path copied");
  assert.equal(readText(when), "Dec 15, 09:05");
  assert.match(readText(nested), /^Undo/);
  assert.equal(readText(count), "3 paths copied");
  setLang("zh");
  assert.equal(readText(joined), "撤销，已复制路径");
  assert.equal(readText(when), "12月15日 09:05");
});

test("a plain string typed by the user is never translated, even when it equals a known Chinese text", () => {
  t("撤销"); // the same text has just been looked up as a key
  assert.equal(readText("撤销"), "撤销");
  setLang("en");
  assert.equal(t("撤销"), "Undo");
  assert.equal(readText("撤销"), "撤销"); // not "Undo"
  assert.equal(readText("abc"), "abc");
  // the same text inside a function is a key, so it is translated
  assert.equal(readText(() => t("撤销")), "Undo");
});

test("a function text still follows the language after more than 300 other translations and an await", async () => {
  const live = () => t("已复制路径");
  const undo = () => t("{action}，剩余 {n} 秒", { action: t("撤销"), n: 5 });
  readText(live);
  readText(undo);
  for (let i = 0; i < 320; i++) t("已选 {n} 个", { n: i });
  await Promise.resolve();
  for (let i = 0; i < 320; i++) t("已选 {n} 个", { n: i });
  setLang("en");
  assert.equal(readText(live), "Path copied");
  assert.match(readText(undo), /^Undo/);
  setLang("zh");
  assert.equal(readText(live), "已复制路径");
  assert.match(readText(undo), /^撤销/);
});

test("reading a function text tracks the language, a plain string does not", () => {
  let n = 0;
  setTracker(() => void n++);
  try {
    readText("纯文字");
    assert.equal(n, 0);
    readText(() => t("已复制路径"));
    assert.ok(n >= 1);
  } finally {
    setTracker(() => {});
  }
});

test("the same key with two translations is refused", () => {
  assert.deepEqual(mergeTables([{ 甲: "a" }, { 甲: "a" }]), { 甲: "a" });
  assert.throws(() => mergeTables([{ 甲: "a" }, { 甲: "b" }]));
});
