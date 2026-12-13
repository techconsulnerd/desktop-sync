import { z } from "zod";

/**
 * Curated remote provider table — the single source of truth for the
 * remotes wizard. The backend receives only a remote type plus a flat
 * parameter map; everything user-facing is derived from this table.
 *
 * OneDrive is intentionally deferred: rclone's RC `config/create` cannot
 * drive rclone's interactive post-OAuth drive chooser. The `custom`
 * provider (generic key/value fallback) covers it and every other type.
 */

export type ProviderFieldKind = "text" | "password" | "number" | "select";

export type ProviderFieldOption = { value: string; label: string };

export type ProviderField = {
  /** rclone parameter key sent to `config/create`. */
  key: string;
  label: string;
  kind: ProviderFieldKind;
  required: boolean;
  placeholder?: string;
  description?: string;
  /** Default inserted into the form (string; numbers source must still be string). */
  defaultValue?: string;
  /** For kind: "select". */
  options?: ProviderFieldOption[];
};

export type Provider = {
  /** rclone remote type (`config/create` `type`). */
  id: string;
  label: string;
  icon: string;
  description: string;
  requiresOAuth: boolean;
  fields: ProviderField[];
  /** Wizard supports free-form key/value parameters (custom fallback). */
  allowKeyValue: boolean;
};

const oauthClientFields: [ProviderField, ProviderField] = [
  {
    key: "client_id",
    label: "Client ID",
    kind: "text",
    required: false,
    placeholder: "Optional — leave empty to use rclone's built-in client",
    description: "Only needed for your own OAuth app credentials.",
  },
  {
    key: "client_secret",
    label: "Client secret",
    kind: "password",
    required: false,
    placeholder: "Optional",
    description: "Only needed for your own OAuth app credentials.",
  },
];

export const providers: Provider[] = [
  {
    id: "local",
    label: "Local",
    icon: "H",
    description: "Local disk or mounted drive. No configuration needed.",
    requiresOAuth: false,
    fields: [],
    allowKeyValue: false,
  },
  {
    id: "drive",
    label: "Google Drive",
    icon: "G",
    description: "Google Drive via OAuth. A browser window opens to authorize.",
    requiresOAuth: true,
    fields: [...oauthClientFields],
    allowKeyValue: true,
  },
  {
    id: "dropbox",
    label: "Dropbox",
    icon: "D",
    description: "Dropbox via OAuth. A browser window opens to authorize.",
    requiresOAuth: true,
    fields: [...oauthClientFields],
    allowKeyValue: true,
  },
  {
    id: "s3",
    label: "S3",
    icon: "S",
    description: "S3-compatible storage (AWS, MinIO, Cloudflare R2).",
    requiresOAuth: false,
    fields: [
      {
        key: "provider",
        label: "Storage provider",
        kind: "select",
        required: true,
        defaultValue: "aws",
        options: [
          { value: "aws", label: "AWS S3" },
          { value: "minio", label: "MinIO" },
          { value: "r2", label: "Cloudflare R2" },
        ],
      },
      {
        key: "access_key_id",
        label: "Access key ID",
        kind: "text",
        required: true,
        placeholder: "AKIA…",
      },
      {
        key: "secret_access_key",
        label: "Secret access key",
        kind: "password",
        required: true,
      },
      {
        key: "region",
        label: "Region",
        kind: "text",
        required: false,
        placeholder: "us-east-1",
        description: "Required for AWS unless set elsewhere.",
      },
      {
        key: "endpoint",
        label: "Endpoint URL",
        kind: "text",
        required: false,
        placeholder: "https://…",
        description: "Required for MinIO / R2, ignored for AWS.",
      },
    ],
    allowKeyValue: true,
  },
  {
    id: "sftp",
    label: "SFTP",
    icon: "F",
    description: "SFTP over SSH. Password or key file.",
    requiresOAuth: false,
    fields: [
      { key: "host", label: "Host", kind: "text", required: true, placeholder: "host.example.com" },
      { key: "port", label: "Port", kind: "number", required: false, defaultValue: "22" },
      { key: "user", label: "User", kind: "text", required: false, placeholder: "Optional" },
      {
        key: "pass",
        label: "Password",
        kind: "password",
        required: false,
        description: "Leave empty to use your SSH agent or key file.",
      },
      {
        key: "key_file",
        label: "SSH key file",
        kind: "text",
        required: false,
        placeholder: "C:\\Users\\…\\.ssh\\id_ed25519",
      },
    ],
    allowKeyValue: true,
  },
  {
    id: "webdav",
    label: "WebDAV",
    icon: "W",
    description: "WebDAV server (Nextcloud, ownCloud, generic).",
    requiresOAuth: false,
    fields: [
      {
        key: "url",
        label: "Server URL",
        kind: "text",
        required: true,
        placeholder: "https://cloud.example.com/remote.php/webdav/",
      },
      {
        key: "vendor",
        label: "Vendor",
        kind: "select",
        required: true,
        defaultValue: "other",
        options: [
          { value: "owncloud", label: "ownCloud" },
          { value: "nextcloud", label: "Nextcloud" },
          { value: "other", label: "Other / generic" },
        ],
      },
      { key: "user", label: "User", kind: "text", required: false },
      { key: "pass", label: "Password", kind: "password", required: false },
    ],
    allowKeyValue: true,
  },
  {
    id: "custom",
    label: "Custom rclone type",
    icon: "+",
    description:
      "Any other rclone backend by type and key/value parameters (also a workaround for deferred providers such as OneDrive).",
    requiresOAuth: false,
    fields: [],
    allowKeyValue: true,
  },
];

export function getProvider(id: string): Provider | undefined {
  return providers.find((p) => p.id === id);
}

/** Default (empty) form values for a provider, including the remote name. */
export function defaultValues(provider: Provider): Record<string, string> {
  const values: Record<string, string> = { name: "" };
  for (const field of provider.fields) {
    values[field.key] = field.defaultValue ?? "";
  }
  if (provider.id === "custom") values._customType = "";
  return values;
}

/** Remote name rule, mirroring `commands/remotes.rs::validate_name`. */
export const remoteNameRule = z
  .string()
  .min(1, "Remote name is required")
  .regex(/^[a-z][a-z0-9_-]*$/, {
    message: "Use a lowercase letter first, then lowercase letters, digits, '_' or '-'",
  });

/**
 * Per-provider zod schema for wizard validation, generated from the
 * curated field list. Keys map directly to rclone parameters.
 */
export function schemaFor(
  provider: Provider,
): z.ZodTypeAny {
  const shape: Record<string, z.ZodTypeAny> = {
    name: remoteNameRule,
  };

  if (provider.id === "custom") {
    shape._customType = z
      .string()
      .min(1, "Remote type is required")
      .regex(/^[a-z0-9_]+$/i, {
        message: "rclone type names are lowercase letters and underscores",
      });
  }

  for (const field of provider.fields) {
    let rule: z.ZodTypeAny;
    if (field.kind === "number") {
      rule = z
        .string()
        .optional()
        .transform((v) => v?.trim() ?? "")
        .superRefine((v, ctx) => {
          if (v === "") {
            if (field.required) {
              ctx.addIssue({ code: z.ZodIssueCode.custom, message: `${field.label} is required` });
            }
            return;
          }
          if (!/^\d+$/.test(v) || Number(v) <= 0) {
            ctx.addIssue({ code: z.ZodIssueCode.custom, message: "Enter a valid port number" });
          }
        });
    } else {
      rule = z
        .string()
        .optional()
        .transform((v) => (v ?? "").trim())
        .superRefine((v, ctx) => {
          if (field.required && v === "") {
            ctx.addIssue({ code: z.ZodIssueCode.custom, message: `${field.label} is required` });
          }
        });
    }
    shape[field.key] = rule;
  }

  return z.object(shape);
}

/** Keys whose values must never be displayed in plain text. */
const secretKeySuffixes = ["_secret", "_key", "_token"];

export function isSecretKey(key: string): boolean {
  if (key === "pass" || key === "password" || key === "token" || key === "secret_access_key") return true;
  return secretKeySuffixes.some((suffix) => key.endsWith(suffix));
}
