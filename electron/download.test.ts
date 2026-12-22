import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs, { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import type { AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

// With a test feed set every url is allowed; the module reads it when it is loaded.
process.env.OPENSVN_UPDATE_FEED = "http://127.0.0.1/";
const { download } = await import("./download.ts");

const DEADLINE_MS = 5000;
const data = randomBytes(8 * 1024 * 1024);
const dir = mkdtempSync(path.join(os.tmpdir(), "opensvn-download-test-"));
const source = path.join(dir, "source.bin");

const strays: unknown[] = [];
const stray = (e: unknown) => void strays.push(e);

const server = http.createServer((req, res) => {
  res.on("error", () => undefined);
  if (req.url === "/missing") return void res.writeHead(404).end("no");
  res.writeHead(200, { "content-length": data.length });
  // Half of the file, then the connection is gone.
  if (req.url === "/cut") return void res.write(data.subarray(0, data.length / 2), () => res.destroy());
  // One piece, then silence.
  if (req.url === "/stall") return void res.write(data.subarray(0, 256 * 1024));
  res.end(data);
});
let base = "";

before(async () => {
  process.on("uncaughtException", stray);
  process.on("unhandledRejection", stray);
  writeFileSync(source, data);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

after(() => {
  server.closeAllConnections();
  server.close();
  rmSync(dir, { recursive: true, force: true });
});

const urls = () => ({ http: `${base}/ok`, file: pathToFileURL(source).href });
let count = 0;
const target = () => path.join(dir, `out-${++count}.part`);

/** Runs a download that must end in time and leave no error behind for the process to catch. */
async function run(url: string, dest: string, signal = new AbortController().signal, onBytes: (n: number) => void = () => {}): Promise<Error | null> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<never>((_resolve, reject) => (timer = setTimeout(() => reject(new Error("the download did not end")), DEADLINE_MS)));
  const result = await Promise.race([download(url, dest, signal, onBytes).then(() => null, (e: Error) => e), late]).finally(() => clearTimeout(timer));
  // Errors of a stream arrive a few turns later.
  await new Promise((resolve) => setTimeout(resolve, 30));
  assert.deepEqual(strays.splice(0), [], "uncaughtException / unhandledRejection");
  return result;
}

for (const kind of ["http", "file"] as const) {
  test(`${kind}: the file arrives as it is`, async () => {
    const dest = target();
    let last = 0;
    assert.equal(await run(urls()[kind], dest, undefined, (n) => (last = n)), null);
    assert.equal(last, data.length);
    assert.ok(readFileSync(dest).equals(data));
  });

  test(`${kind}: cancelled while writing`, async () => {
    for (let i = 0; i < 10; i++) {
      const dest = target();
      const abort = new AbortController();
      const e = await run(urls()[kind], dest, abort.signal, () => abort.abort());
      assert.equal(e?.name, "AbortError");
      rmSync(dest, { force: true });
      assert.ok(!existsSync(dest));
    }
  });

  test(`${kind}: the folder is not there`, async () => {
    const e = await run(urls()[kind], path.join(dir, "gone", "x.part"));
    assert.match(e?.message ?? "", /写入下载文件失败：ENOENT/);
    assert.equal((e as { errorKind?: string }).errorKind, "other");
  });

  test(`${kind}: the disk fills up on the way`, async (ctx) => {
    // createWriteStream takes write / writev from the fs object when it is created.
    const real = createRequire(import.meta.url)("node:fs") as typeof fs;
    const full = () => Object.assign(new Error("ENOSPC: no space left on device, write"), { code: "ENOSPC" });
    const { write, writev } = real;
    let calls = 0;
    const failing = (orig: (...a: never[]) => void) =>
      ((...args: unknown[]) => {
        if (++calls <= 1) return (orig as (...a: unknown[]) => void)(...args);
        setImmediate(() => (args.at(-1) as (e: Error) => void)(full()));
      }) as never;
    ctx.mock.method(real, "write", failing(write as never));
    ctx.mock.method(real, "writev", failing(writev as never));
    const e = await run(urls()[kind], target());
    assert.ok(calls > 1, "the write was not intercepted");
    assert.match(e?.message ?? "", /写入下载文件失败：ENOSPC/);
  });
}

test("http: the server drops the connection", async () => {
  for (let i = 0; i < 30; i++) {
    const dest = target();
    const e = await run(`${base}/cut`, dest);
    assert.equal(e?.message, "下载中断，网络可能断开了");
    assert.equal((e as { errorKind?: string }).errorKind, "network");
    rmSync(dest, { force: true });
  }
});

test("http: writing fails while the server is silent", async () => {
  const e = await run(`${base}/stall`, path.join(dir, "gone", "x.part"));
  assert.match(e?.message ?? "", /写入下载文件失败/);
});

test("http: an error status", async () => {
  const e = await run(`${base}/missing`, target());
  assert.equal(e?.message, "下载服务器返回 404");
});

test("without a test feed only the release hosts are contacted", async () => {
  delete process.env.OPENSVN_UPDATE_FEED;
  const spec = "./download.ts?no-feed";
  const strict = (await import(spec)) as typeof import("./download.ts");
  await assert.rejects(strict.download(`${base}/ok`, target(), new AbortController().signal, () => {}), /不允许访问 127\.0\.0\.1/);
});
