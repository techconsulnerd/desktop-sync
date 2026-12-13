import { describe, expect, it } from "vitest";
import { z } from "zod";
import {
  defaultValues,
  getProvider,
  isSecretKey,
  providers,
  remoteNameRule,
  schemaFor,
} from "./providers";

describe("providers table", () => {
  it("contains the curated providers plus the custom fallback", () => {
    const ids = providers.map((p) => p.id);
    expect(ids).toEqual(
      expect.arrayContaining(["local", "drive", "dropbox", "s3", "sftp", "webdav", "custom"]),
    );
    // OneDrive is deferred and must not appear as a curated entry.
    expect(ids).not.toContain("onedrive");
  });

  it("has unique field keys within each provider", () => {
    for (const provider of providers) {
      const keys = provider.fields.map((f) => f.key).concat("name");
      expect(new Set(keys).size).toBe(keys.length);
    }
  });

  it("marks local as trivial and OAuth providers as OAuth", () => {
    expect(getProvider("local")?.fields).toHaveLength(0);
    expect(getProvider("drive")?.requiresOAuth).toBe(true);
    expect(getProvider("dropbox")?.requiresOAuth).toBe(true);
    for (const id of ["local", "s3", "sftp", "webdav", "custom"]) {
      expect(getProvider(id)?.requiresOAuth).toBe(false);
    }
  });

  it("provides select options for every select field", () => {
    for (const provider of providers) {
      for (const field of provider.fields) {
        if (field.kind === "select") {
          expect(field.options?.length).toBeGreaterThan(0);
          if (field.defaultValue) {
            expect(field.options?.some((o) => o.value === field.defaultValue)).toBe(true);
          }
        }
      }
    }
  });
});

describe("defaultValues", () => {
  it("seeds name and defaults but leaves unspecified keys empty", () => {
    const webdav = getProvider("webdav");
    expect(webdav).toBeDefined();
    const values = defaultValues(webdav!);
    expect(values).toEqual({ name: "", url: "", vendor: "other", user: "", pass: "" });
  });

  it("seeds the custom remote type empty for the custom fallback", () => {
    const custom = getProvider("custom");
    expect(defaultValues(custom!)).toEqual({ name: "", _customType: "" });
  });
});

describe("remoteNameRule", () => {
  it("mirrors the backend name rules", () => {
    expect(remoteNameRule.safeParse("").success).toBe(false);
    expect(remoteNameRule.safeParse("Valid").success).toBe(false);
    expect(remoteNameRule.safeParse("1x").success).toBe(false);
    expect(remoteNameRule.safeParse("valid-name_1").success).toBe(true);
  });
});

describe("schemaFor", () => {
  it("validates required provider fields", () => {
    const s3 = getProvider("s3")!;
    const schema = schemaFor(s3) as z.ZodObject<Record<string, z.ZodTypeAny>>;
    const parsed = schema.safeParse({
      name: "MyRemote",
      provider: "aws",
      access_key_id: "",
      secret_access_key: "x",
    });
    expect(parsed.success).toBe(false);
    if (!parsed.success) {
      const paths = parsed.error.issues.map((i) => i.path[0]);
      expect(paths).toContain("name");
      expect(paths).toContain("access_key_id");
      expect(paths).not.toContain("region");
    }
  });

  it("accepts filled webdav fields (regression: values were never validated)", () => {
    const webdav = getProvider("webdav")!;
    const schema = schemaFor(webdav) as z.ZodObject<Record<string, z.ZodTypeAny>>;
    const ok = schema.safeParse({
      name: "webdav",
      url: "https://example.com/webdav/",
      vendor: "other",
      user: "",
      pass: "",
    });
    expect(ok.success).toBe(true);

    const missing = schema.safeParse({ name: "icewarp", url: "", vendor: "" });
    expect(missing.success).toBe(false);
    if (!missing.success) {
      const paths = missing.error.issues.map((i) => i.path[0]);
      expect(paths).toContain("url");
      expect(paths).toContain("vendor");
    }
  });

  it("requires the custom remote type", () => {
    const custom = getProvider("custom")!;
    const schema = schemaFor(custom) as z.ZodObject<Record<string, z.ZodTypeAny>>;
    expect(schema.safeParse({ name: "onedrive", _customType: "" }).success).toBe(false);
    const ok = schema.safeParse({ name: "onedrive", _customType: "onedrive" });
    expect(ok.success).toBe(true);
  });

  it("rejects invalid port numbers", () => {
    const sftp = getProvider("sftp")!;
    const schema = schemaFor(sftp) as z.ZodObject<Record<string, z.ZodTypeAny>>;
    const bad = schema.safeParse({
      name: "nas",
      host: "nas.lan",
      port: "0",
    });
    expect(bad.success).toBe(false);
    const ok = schema.safeParse({ name: "nas", host: "nas.lan", port: "22" });
    expect(ok.success).toBe(true);
  });
});

describe("isSecretKey", () => {
  it("masks password-like and token keys", () => {
    for (const key of ["pass", "password", "token", "client_secret", "secret_access_key", "refresh_token"]) {
      expect(isSecretKey(key)).toBe(true);
    }
    for (const key of ["client_id", "region", "url", "host", "key_file", "user"]) {
      expect(isSecretKey(key)).toBe(false);
    }
  });
});
