<script lang="ts">
  import { onMount } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import {
    getSettings,
    updateSettings,
    listSchedule,
    probeRclone,
    checkRcloneUpdate,
    updateBundledRclone,
    resetBundledRclone,
    rollbackBundledRclone,
  } from "../api";
  import type { AppSettings, ScheduleSnapshot, RcloneEngineStatus, RcloneUpdateInfo, RcloneSource } from "../types";
  import { isTauri } from "../tauri";

  import * as Card from "$lib/components/ui/card";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { toast } from "svelte-sonner";

  const defaultSettings: AppSettings = {
    bandwidthLimit: "",
    logLevel: "info",
    autostart: false,
    closeToTray: true,
    notifyOnSuccess: true,
    notifyOnFailure: true,
    catchUpMissedRuns: false,
    rcloneSource: "bundled",
    rclonePath: "",
  };

  let settings = $state<AppSettings>({ ...defaultSettings });
  let schedule = $state<ScheduleSnapshot | null>(null);
  let loaded = $state(false);
  let loading = $state(true);
  let saving = $state(false);
  let rcloneStatus = $state<RcloneEngineStatus | null>(null);
  let rcloneUpdate = $state<RcloneUpdateInfo | null>(null);
  let rcloneBusy = $state(false);

  const rcloneSources: Array<{ value: RcloneSource; label: string; description: string }> = [
    { value: "bundled", label: "Built-in rclone", description: "App-shipped rclone, or a verified update stored in app data." },
    { value: "system", label: "Installed on this device", description: "Use an existing rclone CLI found on PATH." },
    { value: "custom", label: "Custom binary", description: "Use a specific rclone / rclone.exe path." },
  ];

  async function load() {
    loading = true;
    try {
      settings = await getSettings();
      loaded = true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to load settings", { description: msg });
    } finally {
      loading = false;
    }
    try {
      schedule = await listSchedule();
    } catch {
      // schedule is optional for this page
    }
    await reloadRcloneStatus();
  }

  async function reloadRcloneStatus() {
    try {
      rcloneStatus = await probeRclone();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to inspect rclone", { description: msg });
    }
  }

  async function checkRcloneUpdateNow() {
    if (rcloneBusy) return;
    rcloneBusy = true;
    try {
      rcloneUpdate = await checkRcloneUpdate();
      toast.success("rclone update check complete");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Could not check rclone updates", { description: msg });
    } finally {
      rcloneBusy = false;
    }
  }

  async function updateRcloneNow() {
    if (rcloneBusy) return;
    const proceed = window.confirm(
      "Update built-in rclone and restart it? Active sync runs or authorization would be interrupted.",
    );
    if (!proceed) return;
    rcloneBusy = true;
    try {
      await updateBundledRclone(true);
      await reloadRcloneStatus();
      rcloneUpdate = null;
      toast.success("Built-in rclone updated");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Could not update rclone", { description: msg });
    } finally {
      rcloneBusy = false;
    }
  }

  async function resetRcloneNow() {
    if (rcloneBusy) return;
    const proceed = window.confirm("Remove the updated rclone copy and restart with app-bundled rclone?");
    if (!proceed) return;
    rcloneBusy = true;
    try {
      await resetBundledRclone(true);
      await reloadRcloneStatus();
      rcloneUpdate = null;
      toast.success("Using app-bundled rclone");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Could not reset rclone", { description: msg });
    } finally {
      rcloneBusy = false;
    }
  }

  async function rollbackRcloneNow() {
    if (rcloneBusy) return;
    const proceed = window.confirm("Roll back to the previous built-in rclone version?");
    if (!proceed) return;
    rcloneBusy = true;
    try {
      await rollbackBundledRclone(true);
      await reloadRcloneStatus();
      rcloneUpdate = null;
      toast.success("Rolled back built-in rclone");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Could not roll back rclone", { description: msg });
    } finally {
      rcloneBusy = false;
    }
  }

  async function chooseRcloneBinary() {
    if (!isTauri()) return;
    const selected = await openDialog({
      title: "Select rclone binary",
      directory: false,
      multiple: false,
    });
    if (typeof selected === "string") {
      settings.rcloneSource = "custom";
      settings.rclonePath = selected;
    }
  }

  async function save() {
    if (!loaded || saving) return;
    saving = true;
    try {
      try {
        settings = await updateSettings(settings);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (
          msg.includes("sync runs are active") &&
          window.confirm("Restarting rclone will interrupt active runs. Continue?")
        ) {
          settings = await updateSettings(settings, true);
        } else {
          throw err;
        }
      }
      toast.success("Settings saved");
      await reloadRcloneStatus();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to save settings", { description: msg });
    } finally {
      saving = false;
    }
  }

  function formatNextRun(value?: string): string {
    if (!value) return "not scheduled";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "not scheduled";
    return date.toLocaleString();
  }

  onMount(() => {
    void load();
  });
</script>

<div class="space-y-4">
  <div class="flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Settings</h1>
      <p class="text-muted-foreground text-sm">Defaults applied to sync jobs, notifications and startup.</p>
    </div>
    <Button size="sm" disabled={loading || saving || !loaded} onclick={save}>
      {saving ? "Saving…" : "Save Settings"}
    </Button>
  </div>

  {#if loading}
    <p class="text-muted-foreground text-sm">Loading settings…</p>
  {:else}
    <Card.Root>
      <Card.Header>
        <Card.Title class="text-base">Transfer Defaults</Card.Title>
        <Card.Description class="text-xs">
          Job-level values take precedence over these defaults.
        </Card.Description>
      </Card.Header>
      <Card.Content class="grid gap-4 sm:grid-cols-2">
        <div class="space-y-1">
          <Label for="bandwidth-limit">Default bandwidth limit</Label>
          <Input
            id="bandwidth-limit"
            bind:value={settings.bandwidthLimit}
            placeholder="e.g. 10M, 500k (blank = unlimited)"
            class="font-mono text-xs"
          />
        </div>
        <div class="space-y-1">
          <Label for="log-level">Log level</Label>
          <select
            id="log-level"
            class="flex h-9 w-full rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            bind:value={settings.logLevel}
          >
            <option value="error">error</option>
            <option value="notice">notice</option>
            <option value="info">info</option>
            <option value="debug">debug</option>
          </select>
        </div>
      </Card.Content>
    </Card.Root>

    <Card.Root>
      <Card.Header>
        <Card.Title class="text-base">rclone engine</Card.Title>
        <Card.Description class="text-xs">
          Choose app-bundled rclone, an existing rclone CLI, or a custom binary. Updating built-in rclone does not reinstall the app.
        </Card.Description>
      </Card.Header>
      <Card.Content class="space-y-4 text-sm">
        <div class="space-y-1">
          <Label for="rclone-source">rclone source</Label>
          <select
            id="rclone-source"
            class="flex h-9 w-full rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            bind:value={settings.rcloneSource}
          >
            {#each rcloneSources as source (source.value)}
              <option value={source.value}>{source.label}</option>
            {/each}
          </select>
          {#if rcloneSources.find((s) => s.value === settings.rcloneSource)?.description}
            <p class="text-xs text-muted-foreground">
              {rcloneSources.find((s) => s.value === settings.rcloneSource)?.description}
            </p>
          {/if}
        </div>

        {#if settings.rcloneSource === "custom"}
          <div class="space-y-1">
            <Label for="rclone-path">Custom rclone binary</Label>
            <div class="flex min-w-0 gap-2">
              <Input
                id="rclone-path"
                bind:value={settings.rclonePath}
                placeholder={"C:\\path\\to\\rclone.exe or /usr/local/bin/rclone"}
                class="min-w-0 font-mono text-xs"
              />
              <Button
                type="button"
                variant="outline"
                size="sm"
                class="shrink-0"
                onclick={chooseRcloneBinary}
                disabled={!isTauri()}
              >
                Browse…
              </Button>
            </div>
          </div>
        {/if}

        <div class="min-w-0 space-y-1 text-xs text-muted-foreground break-words">
          <div>
            Active binary:
            <span class="font-mono break-all">{rcloneStatus?.binaryPath ?? "not found"}</span>
          </div>
          <div>
            Probed version:
            <span class="font-mono break-all">{rcloneStatus?.installedVersion ?? "unknown"}</span>
          </div>
          <div>
            Running version:
            <span class="font-mono break-all">{rcloneStatus?.runningVersion?.version ?? "unknown"}</span>
          </div>
          {#if settings.rcloneSource === "system"}
            <div>
              On PATH: <span class="font-mono break-all">{rcloneStatus?.systemPath ?? "not found"}</span>
            </div>
          {/if}
          {#if rcloneStatus?.source === "bundled"}
            <div>
              Built-in copy:
              <span class="font-mono break-all">{rcloneStatus?.appBundledPath ?? "not found"}</span>
            </div>
            {#if rcloneStatus?.shadowActive}
              <div>
                Using verified app-data update:
                <span class="font-mono break-all">{rcloneStatus.shadowPath}</span>
              </div>
            {/if}
          {/if}
          {#if rcloneStatus?.lastError}
            <div class="text-destructive break-words">{rcloneStatus.lastError}</div>
          {/if}
          {#if rcloneUpdate}
            <div>
              Latest stable:
              <span class="font-mono break-all">{rcloneUpdate.latestVersion ?? "unknown"}</span>;
              {rcloneUpdate.updateAvailable ? "update available" : "no update reported"}
              {#if rcloneUpdate.currentVersion}
                (current <span class="font-mono break-all">{rcloneUpdate.currentVersion}</span>)
              {/if}
            </div>
          {/if}
        </div>

        <div class="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="sm" onclick={reloadRcloneStatus} disabled={rcloneBusy}>
            Refresh
          </Button>
          <Button type="button" variant="outline" size="sm" onclick={checkRcloneUpdateNow} disabled={rcloneBusy || !loaded}>
            Check for rclone updates
          </Button>
          <Button
            type="button"
            size="sm"
            onclick={updateRcloneNow}
            disabled={rcloneBusy || !loaded || settings.rcloneSource !== "bundled"}
          >
            {rcloneBusy ? "Working…" : "Update built-in rclone"}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onclick={resetRcloneNow}
            disabled={rcloneBusy || !loaded || settings.rcloneSource !== "bundled" || !rcloneStatus?.shadowActive}
          >
            Reset to app-bundled
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onclick={rollbackRcloneNow}
            disabled={rcloneBusy || !loaded || settings.rcloneSource !== "bundled" || !rcloneStatus?.shadowBackupActive}
          >
            Roll back
          </Button>
        </div>
        <p class="text-xs text-muted-foreground">
          Save Settings after changing source or custom path. Apply source changes while no sync runs are active when possible.
        </p>
      </Card.Content>
    </Card.Root>

    <Card.Root>
      <Card.Header>
        <Card.Title class="text-base">Application</Card.Title>
        <Card.Description class="text-xs">Startup and window behaviour.</Card.Description>
      </Card.Header>
      <Card.Content class="space-y-3 text-sm">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={settings.autostart} class="rounded border-input text-primary" />
          Launch at login
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={settings.closeToTray} class="rounded border-input text-primary" />
          Keep running in the tray when the window is closed
        </label>
      </Card.Content>
    </Card.Root>

    <Card.Root>
      <Card.Header>
        <Card.Title class="text-base">Notifications</Card.Title>
        <Card.Description class="text-xs">Cancelled runs never send a notification.</Card.Description>
      </Card.Header>
      <Card.Content class="space-y-3 text-sm">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={settings.notifyOnSuccess} class="rounded border-input text-primary" />
          Notify when a run succeeds
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={settings.notifyOnFailure} class="rounded border-input text-primary" />
          Notify when a run fails
        </label>
      </Card.Content>
    </Card.Root>

    <Card.Root>
      <Card.Header>
        <Card.Title class="text-base">Scheduling</Card.Title>
        <Card.Description class="text-xs">
          Missed runs more than a minute late are skipped by default.
        </Card.Description>
      </Card.Header>
      <Card.Content class="space-y-3 text-sm">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={settings.catchUpMissedRuns} class="rounded border-input text-primary" />
          Catch up on missed scheduled runs
        </label>
        <div class="text-xs text-muted-foreground">
          Scheduler status: {schedule?.paused ? "paused (toggle from the tray menu)" : "active (toggle from the tray menu)"}
        </div>
        {#if schedule && schedule.jobs.length > 0}
          <div class="divide-y text-xs">
            {#each schedule.jobs as entry (entry.jobId)}
              <div class="flex items-center justify-between gap-2 py-1.5">
                <span class="min-w-0 text-muted-foreground break-all">Next run for {entry.jobId}</span>
                <span class="shrink-0 font-mono">{formatNextRun(entry.nextRunAt)}</span>
              </div>
            {/each}
          </div>
        {/if}
      </Card.Content>
    </Card.Root>
  {/if}
</div>
