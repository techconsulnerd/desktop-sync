<script lang="ts">
  import { onMount } from "svelte";
  import { listRuns, listJobs } from "../api";
  import { listenJobUpdate, listenJobFinished } from "../events";
  import type { JobRun, SyncJob } from "../types";
  import { activePageStore } from "../stores/active-page.svelte";

  import * as Card from "$lib/components/ui/card";
  import { Badge } from "$lib/components/ui/badge";
  import { Button } from "$lib/components/ui/button";
  import RunErrors from "$lib/components/RunErrors.svelte";
  import { runErrorList } from "$lib/errors";

  let runs = $state<JobRun[]>([]);
  let jobsMap = $state<Record<string, SyncJob>>({});
  let loading = $state(true);
  let filter = $state("all");

  let filteredRuns = $derived(
    filter === "all" ? runs : runs.filter((run) => run.status === filter),
  );

  $effect(() => {
    const unlistenUpdate = listenJobUpdate((_ev) => {
      void refresh();
    });
    const unlistenFinished = listenJobFinished((_ev) => {
      void refresh();
    });
    return () => {
      unlistenUpdate.then((fn) => fn()).catch(() => {});
      unlistenFinished.then((fn) => fn()).catch(() => {});
    };
  });

  async function refresh() {
    try {
      const [allRuns, allJobs] = await Promise.all([listRuns(), listJobs()]);
      runs = allRuns;
      const map: Record<string, SyncJob> = {};
      for (const j of allJobs) {
        map[j.id] = j;
      }
      jobsMap = map;
    } finally {
      loading = false;
    }
  }

  function formatDuration(start: string, finish?: string): string {
    if (!finish) return "in progress";
    const diff = Math.max(0, Math.round((new Date(finish).getTime() - new Date(start).getTime()) / 1000));
    const mins = Math.floor(diff / 60);
    const secs = diff % 60;
    return `${mins}m ${secs}s`;
  }

  function formatBytes(bytes: number): string {
    if (!bytes) return "0 B";
    const k = 1024;
    const sizes = ["B", "KB", "MB", "GB", "TB"];
    const i = Math.min(sizes.length - 1, Math.floor(Math.log(bytes) / Math.log(k)));
    return `${(bytes / Math.pow(k, i)).toFixed(1)} ${sizes[i]}`;
  }

  onMount(() => {
    void refresh();
  });
</script>

<div class="space-y-4">
  <div class="flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Activity</h1>
      <p class="text-muted-foreground text-sm">Execution history across all sync jobs.</p>
    </div>
    <div class="flex items-center gap-2">
      <select
        class="flex h-9 rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
        bind:value={filter}
      >
        <option value="all">All statuses</option>
        <option value="running">Running</option>
        <option value="success">Success</option>
        <option value="failed">Failed</option>
        <option value="cancelled">Cancelled</option>
      </select>
      <Button variant="outline" size="sm" onclick={refresh}>Refresh</Button>
    </div>
  </div>

  {#if loading}
    <p class="text-sm text-muted-foreground">Loading activity…</p>
  {:else if runs.length === 0}
    <Card.Root>
      <Card.Content class="flex flex-col items-center gap-2 py-10 text-center">
        <p class="font-medium">No activity recorded yet</p>
        <p class="text-muted-foreground max-w-sm text-sm">
          Run a sync job manually or wait for scheduled jobs to execute to see run history here.
        </p>
      </Card.Content>
    </Card.Root>
  {:else if filteredRuns.length === 0}
    <Card.Root>
      <Card.Content class="flex flex-col items-center gap-2 py-10 text-center">
        <p class="font-medium">No runs match this filter</p>
        <p class="text-muted-foreground max-w-sm text-sm">
          Choose a different status or refresh the activity list.
        </p>
      </Card.Content>
    </Card.Root>
  {:else}
    <Card.Root>
      <Card.Content class="p-0">
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead class="border-b bg-muted/40 text-xs text-muted-foreground uppercase">
              <tr>
                <th class="px-4 py-3 font-medium">Job Name</th>
                <th class="px-4 py-3 font-medium">Started At</th>
                <th class="px-4 py-3 font-medium">Duration</th>
                <th class="px-4 py-3 font-medium">Status</th>
                <th class="px-4 py-3 text-right font-medium">Action</th>
              </tr>
            </thead>
            <tbody class="divide-y text-xs">
              {#each filteredRuns as run (run.runId)}
                <tr class="hover:bg-muted/20">
                  <td class="px-4 py-3 font-medium">
                    <div class="break-words">{run.jobName || jobsMap[run.jobId]?.name || run.jobId}</div>
                    <div class="mt-0.5 flex items-center gap-1.5">
                      <Badge variant="outline" class="text-[10px] uppercase">{run.trigger || "manual"}</Badge>
                      {#if run.status === "success"}
                        <span class="text-muted-foreground">
                          {run.filesTransferred || 0} file(s) · {formatBytes(run.bytesTransferred || 0)}
                        </span>
                      {/if}
                    </div>
                    <div class="mt-1 max-w-md">
                      <RunErrors errors={runErrorList(run)} />
                    </div>
                  </td>
                  <td class="px-4 py-3 text-muted-foreground">
                    {new Date(run.startedAt).toLocaleString()}
                  </td>
                  <td class="px-4 py-3 text-muted-foreground">
                    {formatDuration(run.startedAt, run.finishedAt)}
                  </td>
                  <td class="px-4 py-3">
                    <Badge
                      variant={run.status === "success"
                        ? "default"
                        : run.status === "failed"
                          ? "destructive"
                          : "secondary"}
                    >
                      {run.status}
                    </Badge>
                  </td>
                  <td class="px-4 py-3 text-right">
                    <Button
                      variant="ghost"
                      size="sm"
                      onclick={() => activePageStore.goToJob(run.jobId)}
                    >
                      View
                    </Button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </Card.Content>
    </Card.Root>
  {/if}
</div>
