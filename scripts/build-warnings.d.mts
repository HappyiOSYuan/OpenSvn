import type { Logger, Plugin } from "vite";
export function warningGate(): { logger: Logger; plugin: Plugin };
