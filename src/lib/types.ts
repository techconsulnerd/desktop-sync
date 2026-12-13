export type Page = "dashboard" | "remotes" | "jobs" | "job-detail" | "activity" | "settings";

export type RemoteSummary = {
  name: string;
  remoteType: string;
};

export type ProviderInfo = {
  name: string;
  prefix: string;
  description: string;
};

export type SyncDirection = "sync" | "copy" | "move";

export type Schedule =
  | { type: "manual" }
  | { type: "interval"; intervalSeconds: number }
  | { type: "daily"; time: string };

export type JobOptions = {
  dryRun: boolean;
  allowDeletes: boolean;
  bandwidth: string;
  excludes: string[];
};

export type SyncJob = {
  id: string;
  name: string;
  direction: SyncDirection;
  source: string;
  destination: string;
  schedule: Schedule;
  options: JobOptions;
  enabled: boolean;
};

export type RunTrigger = "manual" | "scheduled";

export type JobRunStatus = "running" | "success" | "failed" | "cancelled";

/** One error captured during a run. `path` is the failing file, when known. */
export type RunError = {
  message: string;
  path?: string;
  at?: string;
};

export type JobRun = {
  runId: string;
  jobId: string;
  jobName?: string;
  trigger?: RunTrigger;
  startedAt: string;
  finishedAt?: string;
  status: JobRunStatus;
  error?: string;
  bytesTransferred?: number;
  filesTransferred?: number;
  /** Chronological list of captured errors (newer app versions only). */
  errors?: RunError[];
};

export type TransferStats = {
  bytesTotal: number;
  bytesTransferred: number;
  speed: number;
  etaSeconds?: number;
  currentFile?: string;
  filesTransferred?: number;
  errors?: number;
  lastError?: string;
  /** Newest errors captured for the live run. */
  recentErrors?: RunError[];
};

export type ScheduleInfo = {
  jobId: string;
  nextRunAt?: string;
  lastRunAt?: string;
};

export type ScheduleSnapshot = {
  paused: boolean;
  jobs: ScheduleInfo[];
};

export type RcloneSource = "bundled" | "system" | "custom";

export type AppSettings = {
  bandwidthLimit: string;
  logLevel: string;
  autostart: boolean;
  closeToTray: boolean;
  notifyOnSuccess: boolean;
  notifyOnFailure: boolean;
  catchUpMissedRuns: boolean;
  /** Which rclone binary powers the sidecar. */
  rcloneSource: RcloneSource;
  /** Full path when rcloneSource == "custom". */
  rclonePath: string;
};

export type AppInfo = {
  name: string;
  version: string;
};

export type RcloneVersion = {
  version: string;
  os: string;
  arch: string;
  osVersion: string;
};

export type SidecarStatus = {
  running: boolean;
  version: RcloneVersion | null;
  lastError: string | null;
};

export type RcloneEngineStatus = {
  source: RcloneSource;
  binaryPath: string | null;
  binaryFound: boolean;
  installedVersion: string | null;
  runningVersion: RcloneVersion | null;
  shadowActive: boolean;
  shadowPath: string | null;
  shadowBackupPath: string | null;
  shadowBackupActive: boolean;
  appBundledPath: string | null;
  systemPath: string | null;
  customPath: string;
  lastError: string | null;
};

export type RcloneUpdateInfo = {
  currentVersion: string | null;
  latestVersion: string | null;
  updateAvailable: boolean;
  checkedAt: string;
};

export type RcloneUpdateResult = {
  previousVersion: string | null;
  currentVersion: string | null;
  binaryPath: string | null;
  backupPath: string | null;
  checksumVerified: boolean;
  restarted: boolean;
};

export type RemoteAuthorizeResult = { token: string };

export type AuthUrlEvent = {
  requestId: string;
  url: string;
};

export type FolderEntry = {
  name: string;
  path: string;
  isDir: boolean;
};

export type JobUpdateEvent = {
  runId: string;
  jobId: string;
  status: "running" | "success" | "failed" | "cancelled";
  stats?: TransferStats;
};

export type JobFinishedEvent = {
  runId: string;
  jobId: string;
  status: "success" | "failed" | "cancelled";
};
