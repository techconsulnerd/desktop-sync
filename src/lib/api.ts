import { invoke } from "./tauri";
import type {
  AppInfo,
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
const cancelledAuthorizations = new Set<string>();

export async function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

export async function getRcloneVersion(): Promise<RcloneVersion> {
  return invoke<RcloneVersion>("rclone_version");
}

export async function getSidecarStatus(): Promise<SidecarStatus> {
  return invoke<SidecarStatus>("sidecar_status");
}

export async function getRcloneEngineStatus(): Promise<RcloneEngineStatus> {
  return invoke<RcloneEngineStatus>("rclone_engine_status");
}

export async function probeRclone(): Promise<RcloneEngineStatus> {
  return invoke<RcloneEngineStatus>("probe_rclone");
}

export async function checkRcloneUpdate(): Promise<RcloneUpdateInfo> {
  return invoke<RcloneUpdateInfo>("check_rclone_update");
}

export async function updateBundledRclone(force = false, version?: string): Promise<RcloneUpdateResult> {
  return invoke<RcloneUpdateResult>("update_bundled_rclone", { force, version });
}

export async function resetBundledRclone(force = false): Promise<RcloneUpdateResult> {
  return invoke<RcloneUpdateResult>("reset_bundled_rclone", { force });
}

export async function rollbackBundledRclone(force = false): Promise<RcloneUpdateResult> {
  return invoke<RcloneUpdateResult>("rollback_bundled_rclone", { force });
}

export async function restartRclone(force = false): Promise<void> {
  return invoke<void>("restart_rclone", { force });
}

export async function listRemotes(): Promise<RemoteSummary[]> {
  return invoke<RemoteSummary[]>("list_remotes");
}

export async function createRemote(name: string, remoteType: string, parameters: Record<string, unknown>): Promise<RemoteSummary> {
  return invoke<RemoteSummary>("create_remote", { name, remoteType, parameters });
}

export async function deleteRemote(name: string): Promise<void> {
  return invoke<void>("delete_remote", { name });
}

export async function testRemote(name: string): Promise<boolean> {
  return invoke<boolean>("test_remote", { name });
}

export async function remoteAuthorize(
  provider: string,
  requestId: string = crypto.randomUUID(),
  clientId?: string,
  clientSecret?: string,
): Promise<RemoteAuthorizeResult> {
  const id = requestId.toLowerCase();
  if (cancelledAuthorizations.has(id)) throw new Error("authorization cancelled");
  const args: Record<string, unknown> = { provider, requestId };
  if (clientId !== undefined) args.clientId = clientId;
  if (clientSecret !== undefined) args.clientSecret = clientSecret;
  const result = await invoke<RemoteAuthorizeResult>("remote_authorize", args);
  if (cancelledAuthorizations.has(id)) throw new Error("authorization cancelled");
  return result;
}

export async function cancelRemoteAuthorize(requestId: string): Promise<void> {
  cancelledAuthorizations.add(requestId.toLowerCase());
  return invoke<void>("cancel_remote_authorize", { requestId });
}

/** Re-open the local rclone consent link in the default browser. */
export async function openExternalUrl(url: string): Promise<void> {
  return invoke<void>("open_external_url", { url });
}

export async function listJobs(): Promise<SyncJob[]> {
  return invoke<SyncJob[]>("list_jobs");
}

export async function upsertJob(job: SyncJob): Promise<void> {
  return invoke<void>("upsert_job", { job });
}

export async function deleteJob(jobId: string): Promise<void> {
  return invoke<void>("delete_job", { jobId });
}

export async function runJob(jobId: string): Promise<JobRun> {
  return invoke<JobRun>("run_job", { jobId });
}

export async function cancelJob(runId: string): Promise<void> {
  return invoke<void>("cancel_job", { runId });
}

export async function listRuns(jobId?: string): Promise<JobRun[]> {
  return invoke<JobRun[]>("list_runs", { jobId });
}

export async function clearRuns(): Promise<void> {
  return invoke<void>("clear_runs");
}

export async function listSchedule(): Promise<ScheduleSnapshot> {
  return invoke<ScheduleSnapshot>("list_schedule");
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

export async function updateSettings(value: AppSettings, forceRestart = false): Promise<AppSettings> {
  return invoke<AppSettings>("update_settings", { value, forceRestart });
}

export async function getAutostartStatus(): Promise<boolean> {
  return invoke<boolean>("autostart_status");
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  return invoke<boolean>("set_autostart", { enabled });
}

export async function browseFolder(fs: string, path: string): Promise<FolderEntry[]> {
  return invoke<FolderEntry[]>("browse_folder", { fs, path });
}
