<script lang="ts">
  import { onMount } from "svelte";
  import { getAppInfo, getSidecarStatus, getRcloneVersion, listJobs, listSchedule } from "../api";
  import { listenSidecarStatus } from "../events";
  import type { AppInfo, SidecarStatus, RcloneVersion, SyncJob, ScheduleSnapshot } from "../types";
  import { activePageStore } from "../stores/active-page.svelte";

  import * as Card from "$lib/components/ui/card";
  import { Badge } from "$lib/components/ui/badge";
  import { Button } from "$lib/components/ui/button";

  let info = $state<AppInfo | null>(null);
  let sidecar = $state<SidecarStatus | null>(null);
  let version = $state<RcloneVersion | null>(null);
  let jobs = $state<SyncJob[]>([]);
  let schedule = $state<ScheduleSnapshot | null>(null);

  let nextRuns = $derived(
    Object.fromEntries((schedule?.jobs ?? []).map((entry) => [entry.jobId, entry.nextRunAt])),
  );

  // Snapshot + event subscription with async-safe cleanup.
  $effect(() => {
    const unlisten = listenSidecarStatus((status) => {
      sidecar = status;
      if (status.version) version = status.version;
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
    };
  });

  onMount(() => {
    void (async () => {
      info = await getAppInfo();
      sidecar = await getSidecarStatus();
      try {
        version = await getRcloneVersion();
      } catch {
        /* ignore until sidecar is ready */
      }
      try {
        jobs = await listJobs();
      } catch {
        // ignore
      }
      try {
        schedule = await listSchedule();
      } catch {
        // schedule is optional for the dashboard
      }
    })();
  });

  function formatSchedule(job: SyncJob): string {
    if (job.schedule.type === "manual") return "Manual trigger";
    if (job.schedule.type === "interval") {
      const mins = Math.round(job.schedule.intervalSeconds / 60);
      return `Every ${mins >= 60 ? `${(mins / 60).toFixed(1)}h` : `${mins}m`}`;
    }
    if (job.schedule.type === "daily") {
      return `Daily @ ${job.schedule.time}`;
    }
    return "Custom";
  }

  function formatNextRun(value?: string): string | null {
    if (!value) return null;
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return null;
    return date.toLocaleString();
  }
</script>

<div class="space-y-4">
  <h1 class="text-2xl font-semibold tracking-tight">Dashboard</h1>
  <div class="grid gap-3 sm:grid-cols-2">
    <Card.Root>
      <Card.Header class="flex-row items-start justify-between gap-2 space-y-0">
        <div class="min-w-0">
          <Card.Title class="text-sm font-medium">App</Card.Title>
          <Card.Description>
            {#if info}
              {info.name} v{info.version}
            {:else}
              …
            {/if}
          </Card.Description>
        </div>
      </Card.Header>
    </Card.Root>
    <Card.Root>
      <Card.Header class="flex-row items-start justify-between gap-2 space-y-0">
        <div class="min-w-0">
          <Card.Title class="text-sm font-medium">rclone sidecar</Card.Title>
          <Card.Description class="break-words">
            {#if version}
              rclone {version.version} ({version.os}/{version.arch})
            {:else}
              version unknown
            {/if}
          </Card.Description>
        </div>
        {#if sidecar}
          {#if sidecar.running}
            <Badge class="shrink-0">running</Badge>
          {:else}
            <Badge variant="destructive" class="shrink-0">down</Badge>
          {/if}
        {/if}
      </Card.Header>
      <Card.Footer class="min-w-0 text-xs">
        {#if sidecar?.lastError}
          <span class="text-destructive break-words">{sidecar.lastError}</span>
        {/if}
      </Card.Footer>
    </Card.Root>
  </div>

  <Card.Root>
    <Card.Header class="flex-row flex-wrap items-center justify-between gap-2 space-y-0">
      <div class="min-w-0 flex-1">
        <Card.Title class="text-base">Sync Jobs Overview</Card.Title>
        <Card.Description class="text-xs">
          Active and scheduled sync jobs.
          {#if schedule?.paused}
            <span class="text-destructive">Schedules are paused.</span>
          {/if}
        </Card.Description>
      </div>
      <Button
        variant="outline"
        size="sm"
        class="shrink-0"
        onclick={() => activePageStore.go("jobs")}
      >
        Manage Jobs
      </Button>
    </Card.Header>
    <Card.Content>
      {#if jobs.length === 0}
        <p class="text-xs text-muted-foreground py-2">No sync jobs configured yet.</p>
      {:else}
        <div class="divide-y text-xs">
          {#each jobs.slice(0, 5) as job (job.id)}
            <div class="flex items-center justify-between gap-3 py-2">
              <div class="min-w-0 space-y-0.5">
                <button
                  type="button"
                  class="min-w-0 cursor-pointer text-left font-medium break-words hover:underline"
                  onclick={() => activePageStore.goToJob(job.id)}
                >
                  {job.name}
                </button>
                <div class="text-muted-foreground font-mono text-[11px] break-all">
                  {job.source} ➔ {job.destination}
                </div>
              </div>
              <div class="flex shrink-0 items-center gap-2">
                <div class="text-right">
                  <div class="text-muted-foreground">{formatSchedule(job)}</div>
                  {#if formatNextRun(nextRuns[job.id])}
                    <div class="text-[10px] text-muted-foreground">
                      next {formatNextRun(nextRuns[job.id])}
                    </div>
                  {/if}
                </div>
                <Badge variant={job.enabled ? "default" : "secondary"} class="shrink-0">
                  {job.enabled ? "enabled" : "disabled"}
                </Badge>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </Card.Content>
  </Card.Root>
</div>
