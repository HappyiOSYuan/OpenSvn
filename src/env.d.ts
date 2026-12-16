/// <reference types="vite/client" />
declare module "*.vue" {
  import type { DefineComponent } from "vue";
  const component: DefineComponent<object, object, unknown>;
  export default component;
}

interface Window {
  /** Exposed by electron/preload.ts; in demo mode installed by src/mock. */
  opensvn?: {
    /** Resolves to `{ ok }` or `{ err }` (a CommandError); never rejects for backend errors. */
    invoke(method: string, params?: Record<string, unknown>): Promise<{ ok: unknown } | { err: unknown }>;
    on(event: string, cb: (payload: unknown) => void): () => void;
    openDialog(opts: {
      directory?: boolean;
      multiple?: boolean;
      title?: string;
      defaultPath?: string;
      filters?: { name: string; extensions: string[] }[];
    }): Promise<string | string[] | null>;
  };
}
