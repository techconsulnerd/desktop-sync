<script lang="ts">
  import { onMount } from "svelte";
  import { listJobs, listRuns, runJob, cancelJob } from "../api";
  import { listenJobUpdate, listenJobFinished } from "../events";
  import type { SyncJob, JobRun, TransferStats } from "../types";
  import { activePageStore } from "../stores/active-page.svelte";

  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { Badge } from "$lib/components/ui/badge";
  import RunErrors from "$lib/components/RunErrors.svelte";
  import { runErrorList, statsErrorList } from "$lib/errors";
  import { toast } from "svelte-sonner";

  let job = $state<SyncJob | null>(null);
  let runs = $state<JobRun[]>([]);
  let activeRun = $state<JobRun | null>(null);
  let activeRunId = $state<string | null>(null);
  let activeStats = $state<TransferStats | null>(null);
  let isRunning = $state(false);
  let cancelling = $state(false);

  $effect(() => {
    const unlistenUpdate = listenJobUpdate((ev) => {
      if (!job || ev.jobId !== job.id || ev.runId !== activeRunId) return;
      if (ev.status === "running") {
        isRunning = true;
        activeStats = ev.stats || activeStats;
      }
    });

    const unlistenFinished = listenJobFinished((ev) => {
      if (!job || ev.jobId !== job.id || ev.runId !== activeRunId) return;
      isRunning = false;
      activeStats = null;
      activeRun = null;
      activeRunId = null;
      cancelling = false;
      void loadRuns();
    });

    return () => {
      unlistenUpdate.then((fn) => fn()).catch(() => {});
      unlistenFinished.then((fn) => fn()).catch(() => {});
    };
  });

  async function loadData() {
    const jobId = activePageStore.selectedJobId;
    if (!jobId) return;

    try {
      const allJobs = await listJobs();
      job = allJobs.find((j) => j.id === jobId) || null;
      await loadRuns();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to load job details", { description: msg });
    }
  }

  async function loadRuns() {
    if (!job) return;
    try {
      runs = await listRuns(job.id);
      // Runs are newest-first; only one run per job can be active.
      const running = runs.find((run) => run.status === "running");
      if (running) {
        isRunning = true;
        activeRun = running;
        activeRunId = running.runId;
      } else {
        isRunning = false;
        activeRun = null;
        activeRunId = null;
        activeStats = null;
      }
    } catch {
      // ignore
    }
  }

  async function handleStart() {
    if (!job) return;
    try {
      const newRun = await runJob(job.id);
      isRunning = true;
      activeRun = newRun;
      activeRunId = newRun.runId;
      activeStats = null;
      toast.success("Job started");
      await loadRuns();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to start job", { description: msg });
    }
  }

  async function handleCancel() {
    if (!activeRun) return;
    cancelling = true;
    try {
      await cancelJob(activeRun.runId);
      toast.success("Cancel signal sent");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to cancel job", { description: msg });
      cancelling = false;
    }
  }

  function formatBytes(bytes: number): string {
    if (!bytes || bytes === 0) return "0 B";
    const k = 1024;
    const sizes = ["B", "KB", "MB", "GB", "TB"];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return `${(bytes / Math.pow(k, i)).toFixed(1)} ${sizes[i]}`;
  }

  function formatDuration(start: string, finish?: string): string {
    if (!finish) return "in progress";
    const diff = Math.max(0, Math.round((new Date(finish).getTime() - new Date(start).getTime()) / 1000));
    const mins = Math.floor(diff / 60);
    const secs = diff % 60;
    return `${mins}m ${secs}s`;
  }

  onMount(() => {
    void loadData();
  });
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex min-w-0 flex-1 items-center gap-3">
      <Button
        variant="outline"
        size="sm"
        class="shrink-0"
        onclick={() => activePageStore.go("jobs")}
      >
        ← Back to Jobs
      </Button>
      <div class="min-w-0">
        <h1 class="text-2xl font-semibold tracking-tight break-words">
          {job?.name || "Job Detail"}
        </h1>
        <p class="text-xs font-mono text-muted-foreground break-all">
          {job ? `${job.source} ➔ ${job.destination}` : "Loading..."}
        </p>
      </div>
    </div>

    <div class="shrink-0">
      {#if isRunning}
        <Button variant="destructive" size="sm" disabled={cancelling} onclick={handleCancel}>
          {cancelling ? "Cancelling…" : "■ Cancel Run"}
        </Button>
      {:else}
        <Button size="sm" onclick={handleStart}>
          ▶ Run Now
        </Button>
      {/if}
    </div>
  </div>

  <!-- Live Progress Card -->
  <Card.Root>
    <Card.Header>
      <div class="flex items-center justify-between">
        <Card.Title class="text-base">Current Status</Card.Title>
        <Badge variant={isRunning ? "default" : "secondary"}>
          {isRunning ? "running" : "idle"}
        </Badge>
      </div>
    </Card.Header>

    <Card.Content class="space-y-4">
      {#if isRunning}
        <div class="space-y-2">
          <div class="flex justify-between text-xs text-muted-foreground">
            <span>
              {formatBytes(activeStats?.bytesTransferred || 0)} / {formatBytes(activeStats?.bytesTotal || 0)}
            </span>
            <span>
              {activeStats?.bytesTotal
                ? `${Math.round(((activeStats.bytesTransferred || 0) / activeStats.bytesTotal) * 100)}%`
                : "Calculating..."}
            </span>
          </div>

          <div class="h-2 w-full overflow-hidden rounded-full bg-secondary">
            <div
              class="h-full bg-primary transition-all duration-300"
              style="width: {activeStats?.bytesTotal ? `${Math.min(100, Math.round(((activeStats.bytesTransferred || 0) / activeStats.bytesTotal) * 100))}%` : '10%'}"
            ></div>
          </div>

          <div class="grid grid-cols-2 gap-4 pt-2 text-xs">
            <div>
              <span class="text-muted-foreground">Speed: </span>
              <span class="font-medium font-mono">{formatBytes(activeStats?.speed || 0)}/s</span>
            </div>
            <div>
              <span class="text-muted-foreground">ETA: </span>
              <span class="font-medium font-mono">
                {activeStats?.etaSeconds ? `${Math.round(activeStats.etaSeconds)}s` : "Calculating..."}
              </span>
            </div>
            <div>
              <span class="text-muted-foreground">Files: </span>
              <span class="font-medium font-mono">{activeStats?.filesTransferred || 0}</span>
            </div>
            <div>
              <span class="text-muted-foreground">Errors: </span>
              <span class="font-medium font-mono" class:text-destructive={(activeStats?.errors || 0) > 0}>
                {activeStats?.errors || 0}
              </span>
            </div>
          </div>

          <RunErrors
            errors={statsErrorList(activeStats)}
            total={activeStats?.errors}
            variant="status"
          />

          {#if activeStats?.currentFile}
            <div class="truncate text-xs text-muted-foreground font-mono">
              Transferring: {activeStats.currentFile}
            </div>
          {/if}
        </div>
      {:else}
        <p class="text-sm text-muted-foreground">
          No sync execution is currently in progress for this job.
        </p>
      {/if}
    </Card.Content>
  </Card.Root>

  <!-- Run History Card -->
  <Card.Root>
    <Card.Header>
      <Card.Title class="text-base">Recent Runs</Card.Title>
      <Card.Description class="text-xs">Execution history for this specific job.</Card.Description>
    </Card.Header>

    <Card.Content>
      {#if runs.length === 0}
        <p class="text-sm text-muted-foreground py-4 text-center">No runs recorded yet.</p>
      {:else}
        <div class="divide-y text-xs">
          {#each runs as run (run.runId)}
            <div class="flex items-start justify-between gap-4 py-2">
              <div class="min-w-0 space-y-0.5">
                <div class="flex items-center gap-2 font-medium">
                  <span>{new Date(run.startedAt).toLocaleString()}</span>
                  <Badge variant="outline" class="text-[10px] uppercase">
                    {run.trigger || "manual"}
                  </Badge>
                </div>
                <div class="text-muted-foreground">
                  Duration: {formatDuration(run.startedAt, run.finishedAt)}
                  {#if run.status === "success"}
                    · {formatBytes(run.bytesTransferred || 0)} · {run.filesTransferred || 0} file(s)
                  {/if}
                </div>
                <RunErrors errors={runErrorList(run)} />
              </div>
              <div class="shrink-0">
                <Badge
                  variant={run.status === "success"
                    ? "default"
                    : run.status === "failed"
                      ? "destructive"
                      : "secondary"}
                >
                  {run.status}
                </Badge>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </Card.Content>
  </Card.Root>
</div>
