import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("./tauri", () => ({
  invoke: invokeMock,
}));

import { remoteAuthorize } from "./api";

const id = (value: number) => `00000000-0000-4000-8000-${String(value).padStart(12, "0")}`;

describe("remoteAuthorize", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({ token: '{"access_token":"dummy"}' });
  });

  it("forwards custom OAuth client credentials to the backend", async () => {
    await remoteAuthorize("drive", id(1), "custom-client", "custom-secret");

    expect(invokeMock).toHaveBeenCalledWith("remote_authorize", {
      provider: "drive",
      requestId: id(1),
      clientId: "custom-client",
      clientSecret: "custom-secret",
    });
  });

  it("omits client credentials so rclone uses its built-in client", async () => {
    await remoteAuthorize("dropbox", id(2));

    expect(invokeMock).toHaveBeenCalledWith("remote_authorize", {
      provider: "dropbox",
      requestId: id(2),
    });
    expect(invokeMock.mock.calls[0][1]).not.toHaveProperty("clientId");
    expect(invokeMock.mock.calls[0][1]).not.toHaveProperty("clientSecret");
  });
});
