import { describe, expect, it } from "vitest";
import {
  checkRcloneUpdate,
  getRcloneEngineStatus,
  probeRclone,
  resetBundledRclone,
  restartRclone,
  rollbackBundledRclone,
  updateBundledRclone,
} from "./api";

describe("rclone engine API wrappers", () => {
  it("reads engine status and probe", async () => {
    const status = await getRcloneEngineStatus();
    expect(status.source).toBe("bundled");
    expect(status.binaryFound).toBe(true);
    expect(status.binaryPath).toBeTruthy();

    const probed = await probeRclone();
    expect(probed.source).toBe(status.source);
  });

  it("checks updates", async () => {
    const info = await checkRcloneUpdate();
    expect(typeof info.updateAvailable).toBe("boolean");
    expect(info.checkedAt).toBeTruthy();
  });

  it("update, reset, rollback, restart wrappers resolve", async () => {
    await expect(updateBundledRclone(true)).resolves.toMatchObject({ restarted: true });
    await expect(resetBundledRclone(true)).resolves.toMatchObject({ restarted: true });
    await expect(rollbackBundledRclone(true)).resolves.toMatchObject({ restarted: true });
    await expect(restartRclone(true)).resolves.toBeUndefined();
  });
});
