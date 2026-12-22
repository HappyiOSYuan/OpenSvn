import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { absIn, copyDest, copyName } from "../src/utils/openCopy.ts";
import { lockCopy, sweepCopies } from "./openTemp.ts";

const tmp = () => mkdtempSync(path.join(os.tmpdir(), "opensvn-opentemp-"));

test("copy names carry the revision in front of the extension", () => {
  assert.equal(copyName("报价单.xlsx", 1234), "报价单-r1234.xlsx");
  assert.equal(copyName("a.tar.gz", 5), "a.tar-r5.gz");
  assert.equal(copyName("Makefile", 5), "Makefile-r5");
  assert.equal(copyName(".gitignore", 5), ".gitignore-r5");
  assert.equal(copyName('a:b?"c".txt. ', 7), "a_b__c_-r7.txt");
  assert.equal(copyName("x.sh", null), "x.sh");
});

test("equal names get their own folder, with the system's separator", () => {
  assert.equal(copyDest("/tmp/opensvn-open", "k1", "a.txt", 3), "/tmp/opensvn-open/k1/a-r3.txt");
  assert.equal(copyDest("C:\\Temp\\opensvn-open", "k2", "a.txt", 3), "C:\\Temp\\opensvn-open\\k2\\a-r3.txt");
  assert.notEqual(copyDest("/t", "k1", "a.txt", 3), copyDest("/t", "k2", "a.txt", 3));
  assert.equal(absIn("C:\\wc\\", "a/b.txt"), "C:\\wc\\a\\b.txt");
  assert.equal(absIn("/wc", "."), "/wc");
});

test("only copies under the temp folder are made read-only", () => {
  const dir = tmp();
  try {
    const open = path.join(dir, "opensvn-open");
    mkdirSync(path.join(open, "k"), { recursive: true });
    const copy = path.join(open, "k", "a-r3.txt");
    const own = path.join(dir, "own.txt");
    for (const f of [copy, own]) writeFileSync(f, "x");
    lockCopy(realpathSync(copy), open);
    lockCopy(realpathSync(own), open);
    assert.equal(statSync(copy).mode & 0o200, 0);
    assert.notEqual(statSync(own).mode & 0o200, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the sweep removes copies older than seven days, read-only ones too, and follows no link", () => {
  const dir = tmp();
  try {
    const open = path.join(dir, "opensvn-open");
    const outside = path.join(dir, "outside");
    const [old, fresh] = [path.join(open, "old"), path.join(open, "fresh")];
    for (const d of [old, fresh, outside]) mkdirSync(d, { recursive: true });
    for (const d of [old, fresh, outside]) writeFileSync(path.join(d, "f.txt"), "x");
    chmodSync(path.join(old, "f.txt"), 0o444);
    symlinkSync(outside, path.join(old, "link"), "junction");
    const day = 24 * 3600;
    const now = Date.now() / 1000;
    utimesSync(old, now - 8 * day, now - 8 * day);
    utimesSync(fresh, now - 6 * day, now - 6 * day);
    sweepCopies(open);
    assert.equal(existsSync(old), false);
    assert.equal(existsSync(fresh), true);
    assert.equal(existsSync(path.join(outside, "f.txt")), true);
    sweepCopies(path.join(dir, "missing"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
