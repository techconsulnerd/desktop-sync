import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import type { SidecarStatus, JobUpdateEvent, JobFinishedEvent, AuthUrlEvent } from "./types";
import { isTauri } from "./tauri";

export type SidecarStatusListener = (status: SidecarStatus) => void;
export type JobUpdateListener = (event: JobUpdateEvent) => void;
export type JobFinishedListener = (event: JobFinishedEvent) => void;
export type AuthUrlListener = (event: AuthUrlEvent) => void;

/**
 * Subscribe to `sidecar:status` events emitted by the supervisor.
 * In browser mode (outside Tauri) a mock status is emitted once so
 * `scripts/dev-ui.sh` previews stay functional.
 */
export async function listenSidecarStatus(
  listener: SidecarStatusListener,
): Promise<UnlistenFn> {
  if (isTauri()) {
    return listen<SidecarStatus>("sidecar:status", (event) => listener(event.payload));
  }

  const timers: Array<ReturnType<typeof setTimeout>> = [];
  const mockStatus: SidecarStatus = {
    running: true,
    version: {
      version: "v1.75.0 (mock)",
      os: "linux",
      arch: "amd64",
      osVersion: "mock",
    },
    lastError: null,
  };
  timers.push(setTimeout(() => listener(mockStatus), 600));
  return () => {
    for (const t of timers) clearTimeout(t);
  };
}

/**
 * Subscribe to `job:update` events.
 */
export async function listenJobUpdate(
  listener: JobUpdateListener,
): Promise<UnlistenFn> {
  if (isTauri()) {
    return listen<JobUpdateEvent>("job:update", (event) => listener(event.payload));
  }

  // Outside Tauri: browser mock
  return () => {};
}

/**
 * Subscribe to `job:finished` events.
 */
export async function listenJobFinished(
  listener: JobFinishedListener,
): Promise<UnlistenFn> {
  if (isTauri()) {
    return listen<JobFinishedEvent>("job:finished", (event) => listener(event.payload));
  }

  // Outside Tauri: browser mock
  return () => {};
}

/**
 * Subscribe to `remote:auth-url` events, emitted when rclone prints the local
 * OAuth consent link. The UI shows this link so authorization can still be
 * completed when the OS browser opener fails (e.g. Linux AppImage).
 */
export async function listenAuthUrl(
  listener: AuthUrlListener,
): Promise<UnlistenFn> {
  if (isTauri()) {
    return listen<AuthUrlEvent>("remote:auth-url", (event) => listener(event.payload));
  }

  // Outside Tauri: keep previewing the link so the fallback UI stays visible.
  const timer = setInterval(
    () =>
      listener({
        requestId: "*",
        url: "http://127.0.0.1:53682/auth?state=preview",
      }),
    1000,
  );
  return () => clearInterval(timer);
}
