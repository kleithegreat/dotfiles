import { spawn, type ChildProcess } from "node:child_process";

declare const __MAGNITUDE_BIN__: string | undefined;

export interface ServerManagerOptions {
  bin?: string;
  args?: string[];
  pollIntervalMs?: number;
  startupTimeoutMs?: number;
  forceKillGraceMs?: number;
}

export interface ServerManager {
  ensureServer(serverUrl: string, idleTimeoutMinutes: number, abortSignal?: AbortSignal): Promise<void>;
  touchActivity(idleTimeoutMinutes: number): void;
  shutdown(): void;
  isManagedRunning(): boolean;
}

const MAX_STDERR_BYTES = 4096;

export function resolveMagnitudeBin(override?: string): string {
  if (override && override.length > 0) return override;
  if (process.env.MAGNITUDE_BIN && process.env.MAGNITUDE_BIN.length > 0) {
    return process.env.MAGNITUDE_BIN;
  }
  if (typeof __MAGNITUDE_BIN__ === "string" && __MAGNITUDE_BIN__.length > 0) {
    return __MAGNITUDE_BIN__;
  }
  return "magnitude";
}

export function normalizeServerUrl(rawUrl: string): string {
  return rawUrl.trim().replace(/\/+$/, "");
}

function isLocalUrl(serverUrl: string): boolean {
  try {
    const { hostname } = new URL(serverUrl);
    return hostname === "127.0.0.1" || hostname === "localhost" || hostname === "::1" || hostname === "[::1]";
  } catch {
    return false;
  }
}

async function probeHealth(serverUrl: string, signal?: AbortSignal): Promise<boolean> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 1500);
  const onAbort = () => controller.abort();
  signal?.addEventListener("abort", onAbort, { once: true });

  try {
    const res = await fetch(`${serverUrl}/health`, { signal: controller.signal });
    return res.ok;
  } catch {
    return false;
  } finally {
    clearTimeout(timeout);
    signal?.removeEventListener("abort", onAbort);
  }
}

function appendTail(current: string, chunk: Buffer): string {
  const combined = current + chunk.toString("utf8");
  return combined.length <= MAX_STDERR_BYTES
    ? combined
    : combined.slice(combined.length - MAX_STDERR_BYTES);
}

function sendSignalToProcessGroup(pid: number, sig: NodeJS.Signals): void {
  try {
    process.kill(-pid, sig);
  } catch {
    try {
      process.kill(pid, sig);
    } catch {
      // Already exited.
    }
  }
}

function isProcessAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function sleep(ms: number, signal?: AbortSignal): Promise<void> {
  if (signal?.aborted) {
    return Promise.reject(signal.reason ?? new Error("Aborted"));
  }
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      reject(signal?.reason ?? new Error("Aborted"));
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

export function createServerManager(options: ServerManagerOptions = {}): ServerManager {
  const pollIntervalMs = options.pollIntervalMs ?? 250;
  const startupTimeoutMs = options.startupTimeoutMs ?? 60_000;
  const forceKillGraceMs = options.forceKillGraceMs ?? 5_000;

  let child: ChildProcess | null = null;
  let idleTimer: ReturnType<typeof setTimeout> | null = null;
  let startPromise: Promise<void> | null = null;

  function clearIdleTimer(): void {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
  }

  function stopManagedProcess(): void {
    clearIdleTimer();
    const active = child;
    if (!active || active.pid === undefined) {
      child = null;
      return;
    }
    const pid = active.pid;
    child = null;

    sendSignalToProcessGroup(pid, "SIGTERM");

    if (forceKillGraceMs > 0) {
      const killer = setTimeout(() => {
        if (isProcessAlive(pid)) {
          sendSignalToProcessGroup(pid, "SIGKILL");
        }
      }, forceKillGraceMs);
      killer.unref();
    }
  }

  function touchActivity(idleTimeoutMinutes: number): void {
    clearIdleTimer();
    if (child === null || idleTimeoutMinutes <= 0) {
      return;
    }
    const delayMs = idleTimeoutMinutes * 60_000;
    idleTimer = setTimeout(() => {
      stopManagedProcess();
    }, delayMs);
    idleTimer.unref();
  }

  async function startAndWait(serverUrl: string, abortSignal?: AbortSignal): Promise<void> {
    if (await probeHealth(serverUrl, abortSignal)) {
      return;
    }

    if (!isLocalUrl(serverUrl)) {
      throw new Error(
        `Magnitude server at ${serverUrl} is not reachable and cannot be auto-started for a non-local URL.`,
      );
    }

    const bin = resolveMagnitudeBin(options.bin);
    const args = options.args ?? ["serve"];

    let stderrTail = "";
    let exitMessage: string | null = null;

    const spawned = spawn(bin, args, {
      detached: true,
      stdio: ["ignore", "ignore", "pipe"],
      env: process.env,
    });
    child = spawned;
    spawned.unref();

    spawned.stderr?.on("data", (chunk: Buffer) => {
      stderrTail = appendTail(stderrTail, chunk);
    });

    spawned.once("error", (err) => {
      exitMessage = `Failed to spawn ${bin}: ${err.message}`;
      if (child === spawned) child = null;
    });

    spawned.once("exit", (code, sig) => {
      const detail = stderrTail.trim();
      exitMessage = `Magnitude server exited early (code=${code ?? "null"}, signal=${sig ?? "null"})${detail ? `: ${detail}` : ""}`;
      if (child === spawned) {
        child = null;
        clearIdleTimer();
      }
    });

    const deadline = Date.now() + startupTimeoutMs;
    while (Date.now() < deadline) {
      if (abortSignal?.aborted) {
        throw abortSignal.reason ?? new Error("Aborted while starting Magnitude server");
      }
      if (exitMessage !== null) {
        throw new Error(exitMessage);
      }
      if (await probeHealth(serverUrl, abortSignal)) {
        return;
      }
      await sleep(pollIntervalMs, abortSignal);
    }

    stopManagedProcess();
    const detail = stderrTail.trim();
    throw new Error(
      `Timed out waiting for Magnitude server at ${serverUrl}${detail ? `: ${detail}` : ""}`,
    );
  }

  async function ensureServer(
    rawServerUrl: string,
    idleTimeoutMinutes: number,
    abortSignal?: AbortSignal,
  ): Promise<void> {
    const serverUrl = normalizeServerUrl(rawServerUrl);
    if (await probeHealth(serverUrl, abortSignal)) {
      touchActivity(idleTimeoutMinutes);
      return;
    }

    if (!startPromise) {
      startPromise = startAndWait(serverUrl, abortSignal).finally(() => {
        startPromise = null;
      });
    }
    await startPromise;
    touchActivity(idleTimeoutMinutes);
  }

  return {
    ensureServer,
    touchActivity,
    shutdown: stopManagedProcess,
    isManagedRunning: () => child !== null && child.pid !== undefined && isProcessAlive(child.pid),
  };
}

export const serverManager = createServerManager();
