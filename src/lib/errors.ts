import type { JobRun, RunError, TransferStats } from "./types";

function trimErrors(errors: RunError[] | undefined): RunError[] {
  return (errors ?? []).filter((error) => Boolean(error.message?.trim()));
}

/**
 * Normalizes whatever error data exists for a run into a chronological list.
 * Older app versions persisted only a single `error` string, so it becomes a
 * one-entry list when no captured list is present.
 */
export function runErrorList(run: JobRun): RunError[] {
  const captured = trimErrors(run.errors);
  if (captured.length > 0) return captured;
  return run.error?.trim() ? [{ message: run.error.trim() }] : [];
}

/**
 * Normalizes the live stats snapshot into an error list, preferring the
 * captured list emitted by the runner and falling back to `lastError`.
 */
export function statsErrorList(stats: TransferStats | null | undefined): RunError[] {
  const captured = trimErrors(stats?.recentErrors);
  if (captured.length > 0) return captured;
  const last = stats?.lastError?.trim();
  return last ? [{ message: last }] : [];
}

/** "1 error", "3 errors", "31 of 84 errors" — the latter when rclone's error
 * counter says more failures existed than were captured. */
export function errorCountLabel(count: number, total: number | undefined): string {
  const base = count === 1 ? "1 error" : `${count} errors`;
  const known = total && total > count;
  return known ? `showing ${count} of ${total}` : base;
}

/** Plain-text representation of each error so a dialog can offer a single
 * copy action. */
export function formatErrorLines(errors: RunError[]): string {
  return errors
    .map((error) => {
      const prefix = [error.at ? new Date(error.at).toISOString() : "", error.path ?? ""]
        .filter(Boolean)
        .join(" · ");
      return prefix ? `${prefix}\n${error.message}` : error.message;
    })
    .join("\n\n");
}
