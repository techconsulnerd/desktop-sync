<script lang="ts">
  import { onMount } from "svelte";
  import { listJobs, deleteJob, runJob, upsertJob } from "../api";
  import type { SyncJob } from "../types";
  import JobForm from "../components/jobs/JobForm.svelte";
  import { activePageStore } from "../stores/active-page.svelte";

  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { Badge } from "$lib/components/ui/badge";
  import * as AlertDialog from "$lib/components/ui/alert-dialog";
  import { toast } from "svelte-sonner";

  let jobs = $state<SyncJob[]>([]);
  let loading = $state(true);
  let formOpen = $state(false);
  let editingJob = $state<SyncJob | null>(null);

  let deleteOpen = $state(false);
  let deletingJob = $state<SyncJob | null>(null);
  let deleteBusy = $state(false);

  let runningMap = $state<Record<string, boolean>>({});

  async function refresh() {
    loading = true;
    try {
      jobs = await listJobs();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to load sync jobs", { description: msg });
    } finally {
      loading = false;
    }
  }

  function handleCreate() {
    editingJob = null;
    formOpen = true;
  }

  function handleEdit(job: SyncJob) {
    editingJob = job;
    formOpen = true;
  }

  function askDelete(job: SyncJob) {
    deletingJob = job;
    deleteOpen = true;
  }

  async function confirmDelete() {
    if (!deletingJob || deleteBusy) return;
    deleteBusy = true;
    try {
      await deleteJob(deletingJob.id);
      toast.success(`Job "${deletingJob.name}" deleted`);
      deleteOpen = false;
      await refresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to delete job", { description: msg });
    } finally {
      deleteBusy = false;
      deletingJob = null;
    }
  }

  async function handleToggleEnabled(job: SyncJob) {
    try {
      const updated = { ...job, enabled: !job.enabled };
      await upsertJob(updated);
      await refresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to toggle job", { description: msg });
    }
  }

  async function handleRunNow(job: SyncJob) {
    runningMap = { ...runningMap, [job.id]: true };
    try {
      await runJob(job.id);
      toast.success(`Job "${job.name}" started`);
      activePageStore.goToJob(job.id);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error(`Failed to start job "${job.name}"`, { description: msg });
    } finally {
      runningMap = { ...runningMap, [job.id]: false };
    }
  }

  function formatSchedule(job: SyncJob): string {
    if (job.schedule.type === "manual") return "Manual";
    if (job.schedule.type === "interval") {
      const mins = Math.round(job.schedule.intervalSeconds / 60);
      return `Every ${mins >= 60 ? `${(mins / 60).toFixed(1)}h` : `${mins}m`}`;
    }
    if (job.schedule.type === "daily") {
      return `Daily @ ${job.schedule.time}`;
    }
    return "Custom";
  }

  onMount(() => {
    void refresh();
  });
</script>

<div class="space-y-4">
  <div class="flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Sync Jobs</h1>
      <p class="text-muted-foreground text-sm">Define and execute sync tasks between your configured remotes.</p>
    </div>
    <Button onclick={handleCreate}>New Job</Button>
  </div>

  {#if loading}
    <p class="text-muted-foreground text-sm">Loading jobs…</p>
  {:else if jobs.length === 0}
    <Card.Root>
      <Card.Content class="flex flex-col items-center gap-2 py-10 text-center">
        <p class="font-medium">No sync jobs configured yet</p>
        <p class="text-muted-foreground max-w-sm text-sm">
          Create automated or on-demand jobs to synchronize directories across your remotes.
        </p>
        <Button variant="outline" onclick={handleCreate}>Create your first job</Button>
      </Card.Content>
    </Card.Root>
  {:else}
    <div class="grid gap-3">
      {#each jobs as job (job.id)}
        <Card.Root>
          <Card.Header class="flex-row flex-wrap items-center justify-between gap-2 space-y-0 pb-2">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex min-w-0 flex-wrap items-center gap-2">
                <button
                  type="button"
                  class="min-w-0 cursor-pointer text-left hover:underline"
                  onclick={() => activePageStore.goToJob(job.id)}
                >
                  <Card.Title class="text-base break-words">
                    {job.name}
                  </Card.Title>
                </button>
                <Badge variant={job.enabled ? "default" : "secondary"} class="shrink-0">
                  {job.enabled ? "active" : "disabled"}
                </Badge>
                <Badge variant="outline" class="shrink-0 uppercase text-[10px]">
                  {job.direction}
                </Badge>
                {#if job.options.dryRun}
                  <Badge variant="destructive" class="shrink-0 text-[10px]">dry-run</Badge>
                {/if}
              </div>
              <Card.Description class="font-mono text-xs text-muted-foreground break-all">
                <span class="text-foreground">{job.source}</span>
                <span class="mx-1.5 opacity-60">➔</span>
                <span class="text-foreground">{job.destination}</span>
              </Card.Description>
            </div>

            <div class="flex shrink-0 flex-wrap items-center justify-end gap-2">
              <span class="text-xs text-muted-foreground mr-2">{formatSchedule(job)}</span>

              <Button
                size="sm"
                variant="outline"
                disabled={runningMap[job.id]}
                onclick={() => handleRunNow(job)}
              >
                {runningMap[job.id] ? "Starting…" : "▶ Run Now"}
              </Button>

              <Button size="sm" variant="ghost" onclick={() => handleToggleEnabled(job)}>
                {job.enabled ? "Disable" : "Enable"}
              </Button>

              <Button size="sm" variant="ghost" onclick={() => handleEdit(job)}>
                Edit
              </Button>

              <Button
                size="sm"
                variant="ghost"
                class="text-destructive"
                onclick={() => askDelete(job)}
              >
                Delete
              </Button>
            </div>
          </Card.Header>
        </Card.Root>
      {/each}
    </div>
  {/if}
</div>

<JobForm bind:open={formOpen} job={editingJob} onSaved={refresh} />

<AlertDialog.Root bind:open={deleteOpen}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Delete sync job "{deletingJob?.name}"?</AlertDialog.Title>
      <AlertDialog.Description>
        This will remove the job definition. Your underlying remote files will not be deleted.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={deleteBusy}>Cancel</AlertDialog.Cancel>
      <AlertDialog.Action variant="destructive" disabled={deleteBusy} onclick={confirmDelete}>
        {deleteBusy ? "Deleting…" : "Delete"}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
