import { describe, expect, it } from "vitest";
import { errorCountLabel, formatErrorLines, runErrorList, statsErrorList } from "./errors";
import type { JobRun, RunError, TransferStats } from "./types";

const captured: RunError[] = [
  { message: "first failure", path: "a.txt", at: "2026-11-03T10:00:00Z" },
  { message: "second failure", path: "b.txt", at: "2026-11-03T10:00:01Z" },
];

function run(overrides: Partial<JobRun> = {}): JobRun {
  return {
    runId: "r1",
    jobId: "j1",
    startedAt: "2026-11-03T10:00:00Z",
    status: "failed",
    ...overrides,
  } satisfies JobRun;
}

describe("error helpers", () => {
  it("runErrorList prefers the captured list", () => {
    expect(runErrorList(run({ errors: captured, error: "final string" }))).toEqual(captured);
  });

  it("runErrorList falls back to the legacy single-message history", () => {
    const errors = runErrorList(run({ error: "old truncated string only" }));
    expect(errors).toEqual([{ message: "old truncated string only" }]);
  });

  it("runErrorList ignores a legacy string when a captured list exists", () => {
    expect(runErrorList(run({ errors: captured, error: "legacy" })).length).toBe(2);
  });

  it("runErrorList drops blank entries and is empty without error data", () => {
    expect(runErrorList(run({ errors: [{ message: " " }] }))).toEqual([]);
    expect(runErrorList(run({}))).toEqual([]);
    expect(runErrorList(run({ error: "   " }))).toEqual([]);
  });

  it("statsErrorList uses the live captured list", () => {
    const stats = {
      bytesTotal: 0,
      bytesTransferred: 0,
      speed: 0,
      recentErrors: captured,
      lastError: "newest overwrite",
    } as TransferStats;
    expect(statsErrorList(stats)).toEqual(captured);
  });

  it("statsErrorList falls back to lastError", () => {
    const stats = {
      bytesTotal: 0,
      bytesTransferred: 0,
      speed: 0,
      lastError: "transient error",
    } as TransferStats;
    expect(statsErrorList(stats)).toEqual([{ message: "transient error" }]);
    expect(statsErrorList(null)).toEqual([]);
  });

  it("errorCountLabel handles singular, plural, and partial capture", () => {
    expect(errorCountLabel(1, undefined)).toBe("1 error");
    expect(errorCountLabel(3, undefined)).toBe("3 errors");
    expect(errorCountLabel(3, 9)).toBe("showing 3 of 9");
    expect(errorCountLabel(9, 9)).toBe("9 errors");
    expect(errorCountLabel(9, 3)).toBe("9 errors");
  });

  it("formatErrorLines prefixes path and time", () => {
    const text = formatErrorLines([captured[0], { message: "plain" }]);
    expect(text).toBe("2026-11-03T10:00:00.000Z · a.txt\nfirst failure\n\nplain");
  });
});
