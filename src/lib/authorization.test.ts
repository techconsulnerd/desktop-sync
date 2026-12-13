import { afterEach, describe, expect, it, vi } from "vitest";
import { cancelRemoteAuthorize, remoteAuthorize } from "./api";
import { setAuthorizationMockOutcome } from "./tauri";

const id = (value: number) => `00000000-0000-4000-8000-${String(value).padStart(12, "0")}`;

describe("authorization browser contract", () => {
  afterEach(() => {
    setAuthorizationMockOutcome("success");
    vi.useRealTimers();
  });

  it("creates a fresh session for each invocation and rejects concurrent sessions", async () => {
    vi.useFakeTimers();
    const first = remoteAuthorize("drive", id(1));
    await expect(remoteAuthorize("dropbox", id(2))).rejects.toThrow("already in progress");
    await vi.advanceTimersByTimeAsync(1200);
    expect(JSON.parse((await first).token).access_token).toBe("dummy-preview-token");
    const next = remoteAuthorize("dropbox", id(2));
    await vi.advanceTimersByTimeAsync(1200);
    await expect(next).resolves.toHaveProperty("token");
  });

  it("cancels only the matching request and never resolves it with a late token", async () => {
    vi.useFakeTimers();
    const request = remoteAuthorize("drive", id(3));
    const rejected = expect(request).rejects.toThrow("cancelled");
    await cancelRemoteAuthorize(id(4));
    await cancelRemoteAuthorize(id(3));
    await rejected;
    await vi.advanceTimersByTimeAsync(5000);
    await cancelRemoteAuthorize(id(3));
    await expect(remoteAuthorize("drive", id(3))).rejects.toThrow("cancelled");
  });

  it("simulates failure and timeout without reusing a settled promise", async () => {
    vi.useFakeTimers();
    for (const [index, outcome, delay] of [
      [7, "failure", 1200],
      [8, "timeout", 300000],
    ] as const) {
      setAuthorizationMockOutcome(outcome);
      const request = remoteAuthorize("drive", id(index));
      const rejected = expect(request).rejects.toThrow(outcome === "timeout" ? "timed out" : "process failed");
      await vi.advanceTimersByTimeAsync(delay);
      await rejected;
    }
  });

  it("discards a completed token if cancellation wins before IPC delivery", async () => {
    vi.useFakeTimers();
    const request = remoteAuthorize("drive", id(9));
    const rejected = expect(request).rejects.toThrow("cancelled");
    vi.advanceTimersByTime(1200);
    await cancelRemoteAuthorize(id(9));
    await rejected;
  });

  it("remembers cancellation that arrives before authorization registration", async () => {
    await cancelRemoteAuthorize(id(5));
    await expect(remoteAuthorize("drive", id(5))).rejects.toThrow("cancelled");
    await expect(remoteAuthorize("invalid", id(6))).rejects.toThrow("unsupported");
  });
});
