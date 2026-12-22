// Runs `opensvn-core` and speaks its line-delimited JSON protocol (see core/src/rpc.rs).
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { createInterface } from "node:readline";
import { getLang, t } from "../src/i18n/core.ts";

export interface CommandError {
  kind: string;
  code: string | null;
  message: string;
  [key: string]: unknown;
}

export type CoreReply = { ok: unknown } | { err: CommandError };

type Pending = { resolve: (r: CoreReply) => void };

// The app may outlive whatever reads its standard error (the terminal it was started from).
process.stderr.on("error", () => undefined);

const exitError = (): CommandError => ({ kind: "other", code: null, message: t("后端进程已退出") });

export class Core {
  private child: ChildProcessWithoutNullStreams | null = null;
  private pending = new Map<number, Pending>();
  private nextId = 1;
  private restarts = 0;
  private stopping = false;

  constructor(
    private readonly binary: string,
    private readonly configDir: string,
    private readonly onEvent: (event: string, payload: unknown) => void,
  ) {}

  start(): void {
    const child = spawn(this.binary, ["--config-dir", this.configDir, "--lang", getLang()], { windowsHide: true });
    this.child = child;
    // A broken pipe must not be an uncaught exception (the exit handler deals with the dead process). readline passes on errors of its input.
    createInterface({ input: child.stdout })
      .on("line", (line) => this.handleLine(line))
      .on("error", () => undefined);
    child.stderr.on("error", () => undefined);
    // Logs only; the protocol never uses standard error.
    child.stderr.on("data", (chunk: Buffer) => process.stderr.write(chunk));
    child.stdin.on("error", () => undefined);
    child.on("error", () => this.handleExit(child));
    child.on("exit", () => this.handleExit(child));
  }

  private handleLine(line: string): void {
    let msg: { id?: number; ok?: unknown; err?: CommandError; event?: string; payload?: unknown };
    try {
      msg = JSON.parse(line);
    } catch {
      return;
    }
    if (typeof msg.event === "string") {
      this.onEvent(msg.event, msg.payload);
      return;
    }
    if (typeof msg.id !== "number") return;
    const pending = this.pending.get(msg.id);
    if (!pending) return;
    this.pending.delete(msg.id);
    pending.resolve(msg.err ? { err: msg.err } : { ok: msg.ok ?? null });
  }

  private handleExit(child: ChildProcessWithoutNullStreams): void {
    if (this.child !== child) return;
    this.child = null;
    for (const pending of this.pending.values()) pending.resolve({ err: exitError() });
    this.pending.clear();
    if (this.stopping) return;
    if (this.restarts < 1) {
      this.restarts += 1;
      this.start();
    }
  }

  invoke(method: string, params: unknown): Promise<CoreReply> {
    const child = this.child;
    if (!child || !child.stdin.writable) return Promise.resolve({ err: exitError() });
    const id = this.nextId++;
    return new Promise((resolve) => {
      this.pending.set(id, { resolve });
      child.stdin.write(JSON.stringify({ id, method, params }) + "\n", (error) => {
        if (error && this.pending.delete(id)) resolve({ err: exitError() });
      });
    });
  }

  /** Close the child's stdin and wait for it to exit; kill it after `timeoutMs`. */
  async stop(timeoutMs = 3000): Promise<void> {
    this.stopping = true;
    const child = this.child;
    if (!child) return;
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        child.kill();
        resolve();
      }, timeoutMs);
      child.once("exit", () => {
        clearTimeout(timer);
        resolve();
      });
      child.stdin.end();
    });
  }
}
