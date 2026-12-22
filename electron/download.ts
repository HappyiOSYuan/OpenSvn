// The updater's transport: which urls may be contacted, and streaming one into a file. No electron here, so `node --test` can use it.
import { createReadStream, createWriteStream, statSync } from "node:fs";
import type { UpdateErrorKind } from "../src/api/updateTypes";
import { t } from "../src/i18n/core.ts";

export const USER_AGENT = "OpenSvn-Updater";
const ALLOWED_HOSTS = [/^api\.github\.com$/, /^github\.com$/, /(^|\.)githubusercontent\.com$/];

export const feedEnv = process.env.OPENSVN_UPDATE_FEED?.trim() || "";

export class UpdateError extends Error {
  readonly errorKind: UpdateErrorKind;
  /** The message in the current language. */
  readonly say: () => string;
  readonly extra: { reason?: "dmg" | "dir" | "admin"; path?: string };

  constructor(errorKind: UpdateErrorKind, say: () => string, extra: { reason?: "dmg" | "dir" | "admin"; path?: string } = {}) {
    super(say());
    this.errorKind = errorKind;
    this.say = say;
    this.extra = extra;
  }
}

export function assertAllowed(url: string): void {
  const u = new URL(url);
  if (feedEnv) return;
  if (u.protocol !== "https:" || !ALLOWED_HOSTS.some((re) => re.test(u.hostname))) throw new UpdateError("other", () => t("不允许访问 {host}", { host: u.hostname }));
}

export const fileUrlPath = (url: string): string => decodeURIComponent(new URL(url).pathname);

/**
 * Stream a url (http or file) into `dest`, reporting bytes. When this returns or throws, `dest` is closed.
 * A write that fails (disk full, folder gone) ends the download with an UpdateError.
 */
export async function download(url: string, dest: string, signal: AbortSignal, onBytes: (bytes: number, total: number) => void): Promise<void> {
  assertAllowed(url);
  const out = createWriteStream(dest);
  const closed = new Promise<void>((resolve) => out.once("close", () => resolve()));
  /** Ends a read that may never deliver another byte, once writing is impossible. */
  let stopReading = (): void => {};
  // Without this listener an error of the stream (a failed write, or one still pending at destroy()) is an uncaught exception.
  out.on("error", () => stopReading());

  const checkWritten = (): void => {
    const e = out.errored;
    if (e) throw new UpdateError("other", () => t("写入下载文件失败：{reason}", { reason: e.message }));
  };
  const abortIfNeeded = () => {
    if (signal.aborted) throw new DOMException("aborted", "AbortError");
  };
  const write = async (chunk: Uint8Array): Promise<void> => {
    checkWritten();
    if (out.write(chunk)) return;
    // A failed stream never drains, it closes.
    await new Promise<void>((resolve) => {
      const done = () => {
        out.off("drain", done);
        out.off("close", done);
        resolve();
      };
      out.on("drain", done);
      out.on("close", done);
    });
    checkWritten();
  };

  try {
    if (url.startsWith("file:")) {
      const src = fileUrlPath(url);
      const total = statSync(src).size;
      let bytes = 0;
      for await (const chunk of createReadStream(src)) {
        abortIfNeeded();
        await write(chunk as Buffer);
        bytes += (chunk as Buffer).length;
        onBytes(bytes, total);
      }
    } else {
      let res: Response;
      try {
        res = await fetch(url, { headers: { "User-Agent": USER_AGENT }, signal });
      } catch (e) {
        if ((e as Error)?.name === "AbortError") throw e;
        throw new UpdateError("network", () => t("无法连接下载服务器，请检查网络"));
      }
      if (!res.ok || !res.body) {
        void res.body?.cancel().catch(() => undefined);
        throw new UpdateError("network", () => t("下载服务器返回 {status}", { status: res.status }));
      }
      const total = Number(res.headers.get("content-length")) || 0;
      let bytes = 0;
      const reader = res.body.getReader();
      const release = (): void => void reader.cancel().catch(() => undefined);
      stopReading = release;
      try {
        for (;;) {
          checkWritten();
          let r: ReadableStreamReadResult<Uint8Array>;
          try {
            r = await reader.read();
          } catch (e) {
            if ((e as Error)?.name === "AbortError") throw e;
            throw new UpdateError("network", () => t("下载中断，网络可能断开了"));
          }
          if (r.done) break;
          abortIfNeeded();
          await write(r.value);
          bytes += r.value.length;
          onBytes(bytes, total);
        }
      } catch (e) {
        release();
        throw e;
      }
    }
    checkWritten();
    out.end();
    await closed;
    checkWritten();
  } catch (e) {
    // The first error is the one to report; whatever the stream says while being torn down is not.
    out.destroy();
    await closed;
    throw e;
  }
}
