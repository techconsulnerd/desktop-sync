import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { version as packageVersion } from "../../package.json";
import type { AppInfo } from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && !!window.__TAURI_INTERNALS__;
}

import type {
  AppSettings,
  RemoteSummary,
  RcloneVersion,
  SidecarStatus,
  RcloneEngineStatus,
  RcloneUpdateInfo,
  RcloneUpdateResult,
  RemoteAuthorizeResult,
  SyncJob,
  JobRun,
  FolderEntry,
  ScheduleSnapshot,
} from "./types";
type MockSession = {
  requestId: string;
  timer: ReturnType<typeof setTimeout>;
  reject: (error: Error) => void;
};

let authorization: MockSession | null = null;
const usedAuthorizationIds = new Set<string>();
let authorizationOutcome: "success" | "failure" | "timeout" = "success";

export function setAuthorizationMockOutcome(outcome: typeof authorizationOutcome): void {
  if (authorization) throw new Error("authorization already in progress");
  authorizationOutcome = outcome;
}

function authorizationId(args?: Record<string, unknown>): string {
  const id = args?.requestId;
  if (typeof id !== "string" || !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id)) {
    throw new Error("invalid authorization request ID");
  }
  return id.toLowerCase();
}

function mockAuthorize(args?: Record<string, unknown>): Promise<RemoteAuthorizeResult> {
  if (args?.provider !== "drive" && args?.provider !== "dropbox") {
    throw new Error("unsupported authorization provider");
  }
  const requestId = authorizationId(args);
  if (usedAuthorizationIds.has(requestId)) {
    throw new Error("authorization request cancelled or already used");
  }
  if (authorization) throw new Error("authorization already in progress");
  usedAuthorizationIds.add(requestId);
  const outcome = authorizationOutcome;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      if (authorization?.requestId !== requestId) return;
      authorization = null;
      if (outcome !== "success") {
        reject(new Error(outcome === "timeout" ? "authorization timed out" : "authorization process failed"));
        return;
      }
      resolve({ token: JSON.stringify({ access_token: "dummy-preview-token" }) });
    }, outcome === "timeout" ? 300000 : 1200);
    authorization = { requestId, timer, reject };
  });
}

function mockCancelAuthorize(args?: Record<string, unknown>): void {
  const requestId = authorizationId(args);
  usedAuthorizationIds.add(requestId);
  if (authorization?.requestId !== requestId) return;
  const active = authorization;
  authorization = null;
  clearTimeout(active.timer);
  active.reject(new Error("authorization cancelled"));
}

const defaultSettings: AppSettings = {
  bandwidthLimit: "",
  logLevel: "info",
  autostart: false,
  closeToTray: true,
  notifyOnSuccess: true,
  notifyOnFailure: true,
  catchUpMissedRuns: false,
  rcloneSource: "bundled",
  rclonePath: "",
};

const mockRcloneVersion = { version: "v1.75.0 (mock)", os: "linux", arch: "amd64", osVersion: "mock" } satisfies RcloneVersion;
const mockRcloneEngineStatus = {
  source: "bundled",
  binaryPath: "/app/rclone",
  binaryFound: true,
  installedVersion: mockRcloneVersion.version,
  runningVersion: mockRcloneVersion,
  shadowActive: false,
  shadowPath: "/app-data/rclone-updates/rclone",
  shadowBackupPath: null,
  shadowBackupActive: false,
  appBundledPath: "/app/rclone",
  systemPath: "/usr/bin/rclone",
  customPath: "",
  lastError: null,
} satisfies RcloneEngineStatus;

const mockRcloneUpdateInfo = {
  currentVersion: mockRcloneVersion.version,
  latestVersion: mockRcloneVersion.version,
  updateAvailable: false,
  checkedAt: new Date().toISOString(),
} satisfies RcloneUpdateInfo;

const mockRcloneUpdateResult = {
  previousVersion: mockRcloneVersion.version,
  currentVersion: mockRcloneVersion.version,
  binaryPath: mockRcloneEngineStatus.binaryPath,
  backupPath: null,
  checksumVerified: true,
  restarted: true,
} satisfies RcloneUpdateResult;

const failedMockRun: JobRun = {
  runId: "mock-run-failed",
  jobId: "demo-job-1",
  jobName: "Documents Backup",
  trigger: "scheduled",
  startedAt: new Date(Date.now() - 7200000).toISOString(),
  finishedAt: new Date(Date.now() - 7000000).toISOString(),
  status: "failed",
  error: "corrupted on transfer: sizes differ src(webdav root 'ok@nas.local/Documents') 22 vs dst(Local file system) 46",
  bytesTransferred: 640000,
  filesTransferred: 4,
  errors: [
    {
      message: "corrupted on transfer: sizes differ src(webdav root 'ok@nas.local/Documents') 22 vs dst(Local file system) 46",
      path: "Downloads/pdf24-creator-11.13.2-x64.exe",
      at: new Date(Date.now() - 7100000).toISOString(),
    },
    {
      message: "no OAuth token was found or token is expired",
      path: "Reports/q3-budget.xlsx",
      at: new Date(Date.now() - 7050000).toISOString(),
    },
  ],
};

const mocks: Record<string, unknown> = {
  app_info: { name: "desktop-sync", version: packageVersion } satisfies AppInfo,
  rclone_version: mockRcloneVersion,
  sidecar_status: { running: true, version: mockRcloneVersion, lastError: null } satisfies SidecarStatus,
  rclone_engine_status: mockRcloneEngineStatus,
  probe_rclone: mockRcloneEngineStatus,
  check_rclone_update: mockRcloneUpdateInfo,
  update_bundled_rclone: mockRcloneUpdateResult,
  reset_bundled_rclone: mockRcloneUpdateResult,
  rollback_bundled_rclone: mockRcloneUpdateResult,
  restart_rclone: undefined,
  list_remotes: [
    { name: "gdrive", remoteType: "drive" },
    { name: "localdisk", remoteType: "local" },
  ] satisfies RemoteSummary[],
  create_remote: (args?: Record<string, unknown>) => ({ name: String(args?.name ?? "new"), remoteType: String(args?.remoteType ?? "local") }) satisfies RemoteSummary,
  delete_remote: undefined,
  test_remote: true,
  remote_authorize: mockAuthorize,
  cancel_remote_authorize: mockCancelAuthorize,
  open_external_url: undefined,
  list_jobs: [
    {
      id: "demo-job-1",
      name: "Documents Backup",
      direction: "sync",
      source: "localdisk:/home/user/Documents",
      destination: "gdrive:/DocumentsBackup",
      schedule: { type: "interval", intervalSeconds: 3600 },
      options: {
        dryRun: false,
        allowDeletes: false,
        bandwidth: "10M",
        excludes: [".tmp", "node_modules/**"],
      },
      enabled: true,
    },
  ] satisfies SyncJob[],
  upsert_job: undefined,
  delete_job: undefined,
  run_job: (args?: Record<string, unknown>) =>
    ({
      runId: "mock-run-123",
      jobId: String(args?.jobId ?? "demo-job-1"),
      jobName: "Documents Backup",
      trigger: "manual",
      startedAt: new Date().toISOString(),
      status: "running",
      bytesTransferred: 0,
      filesTransferred: 0,
    }) satisfies JobRun,
  cancel_job: undefined,
  list_runs: [
    {
      runId: "mock-run-prev",
      jobId: "demo-job-1",
      jobName: "Documents Backup",
      trigger: "manual",
      startedAt: new Date(Date.now() - 3600000).toISOString(),
      finishedAt: new Date(Date.now() - 3500000).toISOString(),
      status: "success",
      bytesTransferred: 1048576,
      filesTransferred: 12,
    },
    failedMockRun,
  ] satisfies JobRun[],
  clear_runs: undefined,
  list_schedule: {
    paused: false,
    jobs: [
      {
        jobId: "demo-job-1",
        nextRunAt: new Date(Date.now() + 3600000).toISOString(),
        lastRunAt: new Date(Date.now() - 3500000).toISOString(),
      },
    ],
  } satisfies ScheduleSnapshot,
  get_settings: () => ({ ...defaultSettings }) satisfies AppSettings,
  update_settings: (args?: Record<string, unknown>) =>
    ({ ...defaultSettings, ...(args?.value as Partial<AppSettings> | undefined) }) as AppSettings,
  autostart_status: false,
  set_autostart: (args?: Record<string, unknown>) => Boolean(args?.enabled),
  browse_folder: [
    { name: "Documents", path: "Documents", isDir: true },
    { name: "Pictures", path: "Pictures", isDir: true },
    { name: "report.pdf", path: "report.pdf", isDir: false },
  ] satisfies FolderEntry[],
};

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri()) {
    return tauriInvoke<T>(cmd, args);
  }
  if (cmd in mocks) {
    const m = mocks[cmd];
    if (typeof m === "function") {
      return (m as (a?: Record<string, unknown>) => T)(args) as T;
    }
    return m as T;
  }
  throw new Error(`Command ${cmd} not mocked for browser preview`);
}
