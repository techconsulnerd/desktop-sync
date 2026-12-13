import { describe, expect, it } from "vitest";
import {
  listJobs,
  upsertJob,
  deleteJob,
  runJob,
  cancelJob,
  listRuns,
  clearRuns,
  listSchedule,
  getSettings,
  updateSettings,
  getAutostartStatus,
  setAutostart,
  browseFolder,
} from "./api";
import type { SyncJob } from "./types";

describe("jobs API wrappers", () => {
  it("listJobs returns array", async () => {
    const jobs = await listJobs();
    expect(Array.isArray(jobs)).toBe(true);
    expect(jobs.length).toBeGreaterThan(0);
    expect(jobs[0].name).toBe("Documents Backup");
  });

  it("upsertJob and deleteJob complete without error", async () => {
    const testJob: SyncJob = {
      id: "test-job",
      name: "Test Job",
      direction: "sync",
      source: "local:/src",
      destination: "local:/dst",
      schedule: { type: "manual" },
      options: {
        dryRun: false,
        allowDeletes: false,
        bandwidth: "",
        excludes: [],
      },
      enabled: true,
    };
    await expect(upsertJob(testJob)).resolves.toBeUndefined();
    await expect(deleteJob("test-job")).resolves.toBeUndefined();
  });

  it("runJob triggers run and returns JobRun object", async () => {
    const run = await runJob("demo-job-1");
    expect(run).toBeDefined();
    expect(run.status).toBe("running");
    expect(run.jobId).toBe("demo-job-1");
  });

  it("cancelJob resolves", async () => {
    await expect(cancelJob("mock-run-123")).resolves.toBeUndefined();
  });

  it("clearRuns resolves", async () => {
    await expect(clearRuns()).resolves.toBeUndefined();
  });

  it("listSchedule returns a snapshot", async () => {
    const snapshot = await listSchedule();
    expect(snapshot.paused).toBe(false);
    expect(snapshot.jobs[0].jobId).toBe("demo-job-1");
    expect(snapshot.jobs[0].nextRunAt).toBeTruthy();
  });

  it("settings wrappers round-trip values", async () => {
    const settings = await getSettings();
    expect(settings.logLevel).toBe("info");
    expect(settings.notifyOnFailure).toBe(true);

    const updated = await updateSettings({
      ...settings,
      bandwidthLimit: "5M",
      catchUpMissedRuns: true,
    });
    expect(updated.bandwidthLimit).toBe("5M");
    expect(updated.catchUpMissedRuns).toBe(true);
    expect(updated.rcloneSource).toBe("bundled");

    const custom = await updateSettings({
      ...settings,
      rcloneSource: "custom",
      rclonePath: "/usr/local/bin/rclone",
    });
    expect(custom.rcloneSource).toBe("custom");
    expect(custom.rclonePath).toBe("/usr/local/bin/rclone");
  });

  it("autostart wrappers reflect the requested state", async () => {
    expect(await getAutostartStatus()).toBe(false);
    expect(await setAutostart(true)).toBe(true);
    expect(await setAutostart(false)).toBe(false);
  });

  it("listRuns returns array of runs", async () => {
    const runs = await listRuns("demo-job-1");
    expect(Array.isArray(runs)).toBe(true);
    expect(runs.length).toBeGreaterThan(0);
    expect(runs[0].status).toBe("success");
  });

  it("browseFolder returns folder entries", async () => {
    const entries = await browseFolder("gdrive:", "");
    expect(Array.isArray(entries)).toBe(true);
    expect(entries.length).toBeGreaterThan(0);
    expect(entries[0].name).toBe("Documents");
    expect(entries[0].isDir).toBe(true);
  });
});
