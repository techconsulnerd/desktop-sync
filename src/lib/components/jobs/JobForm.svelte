<script lang="ts">
  import type { SyncJob, SyncDirection } from "../../types";
  import { upsertJob } from "../../api";
  import FolderPicker from "./FolderPicker.svelte";
  import * as Dialog from "../ui/dialog";
  import { Button } from "../ui/button";
  import { Input } from "../ui/input";
  import { Label } from "../ui/label";
  import { toast } from "svelte-sonner";

  let {
    open = $bindable(false),
    job = null,
    onSaved,
  }: {
    open: boolean;
    job: SyncJob | null;
    onSaved: () => void;
  } = $props();

  let name = $state("");
  let direction = $state<SyncDirection>("sync");
  let source = $state("");
  let destination = $state("");
  let scheduleType = $state<"manual" | "interval" | "daily">("manual");
  let intervalSeconds = $state(3600);
  let dailyTime = $state("02:00");
  let dryRun = $state(false);
  let allowDeletes = $state(false);
  let bandwidth = $state("");
  let excludes = $state("");
  let enabled = $state(true);
  let saving = $state(false);

  $effect(() => {
    if (open) {
      if (job) {
        name = job.name;
        direction = job.direction;
        source = job.source;
        destination = job.destination;
        scheduleType = job.schedule.type;
        if (job.schedule.type === "interval") {
          intervalSeconds = job.schedule.intervalSeconds;
        } else if (job.schedule.type === "daily") {
          dailyTime = job.schedule.time;
        }
        dryRun = job.options.dryRun;
        allowDeletes = job.options.allowDeletes;
        bandwidth = job.options.bandwidth || "";
        excludes = (job.options.excludes || []).join("\n");
        enabled = job.enabled;
      } else {
        name = "";
        direction = "sync";
        source = "";
        destination = "";
        scheduleType = "manual";
        intervalSeconds = 3600;
        dailyTime = "02:00";
        dryRun = false;
        allowDeletes = false;
        bandwidth = "";
        excludes = "";
        enabled = true;
      }
    }
  });

  async function handleSave(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim()) {
      toast.error("Job name is required");
      return;
    }
    if (!source.trim()) {
      toast.error("Source path is required");
      return;
    }
    if (!destination.trim()) {
      toast.error("Destination path is required");
      return;
    }
    if (source.trim() === destination.trim()) {
      toast.error("Source and destination must be different");
      return;
    }
    if (scheduleType === "interval" && Number(intervalSeconds) < 60) {
      toast.error("Intervals must be at least 60 seconds");
      return;
    }

    saving = true;

    const schedule =
      scheduleType === "interval"
        ? { type: "interval" as const, intervalSeconds: Number(intervalSeconds) || 3600 }
        : scheduleType === "daily"
          ? { type: "daily" as const, time: dailyTime }
          : { type: "manual" as const };

    const excludeList = excludes
      .split("\n")
      .map((s) => s.trim())
      .filter(Boolean);

    const targetJob: SyncJob = {
      id: job ? job.id : crypto.randomUUID(),
      name: name.trim(),
      direction,
      source: source.trim(),
      destination: destination.trim(),
      schedule,
      options: {
        dryRun,
        allowDeletes,
        bandwidth: bandwidth.trim(),
        excludes: excludeList,
      },
      enabled,
    };

    try {
      await upsertJob(targetJob);
      toast.success(job ? "Job updated" : "Job created");
      open = false;
      onSaved();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      toast.error("Failed to save job", { description: msg });
    } finally {
      saving = false;
    }
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content class="sm:max-w-lg max-h-[90vh] overflow-y-auto">
    <Dialog.Header>
      <Dialog.Title>{job ? "Edit Sync Job" : "New Sync Job"}</Dialog.Title>
      <Dialog.Description>Configure directory paths and sync options.</Dialog.Description>
    </Dialog.Header>

    <form onsubmit={handleSave} class="space-y-4 py-2">
      <div class="space-y-1">
        <Label for="job-name">Job Name</Label>
        <Input id="job-name" bind:value={name} placeholder="e.g. Daily Documents Backup" required />
      </div>

      <div class="grid grid-cols-2 gap-3">
        <div class="space-y-1">
          <Label for="job-direction">Operation</Label>
          <select
            id="job-direction"
            class="flex h-9 w-full rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            bind:value={direction}
          >
            <option value="sync">Sync (mirror)</option>
            <option value="copy">Copy (additive)</option>
            <option value="move">Move (delete source)</option>
          </select>
        </div>

        <div class="space-y-1 flex flex-col justify-end pb-1.5">
          <label class="flex items-center gap-2 text-sm font-medium cursor-pointer">
            <input type="checkbox" bind:checked={enabled} class="rounded border-input text-primary" />
            Enable Job
          </label>
        </div>
      </div>

      <div class="space-y-3 rounded-lg border p-3 bg-muted/20">
        <FolderPicker bind:value={source} label="Source Path" />
        <FolderPicker bind:value={destination} label="Destination Path" />
      </div>

      <div class="space-y-3 rounded-lg border p-3 bg-muted/20">
        <div class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">Schedule</div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <select
              class="flex h-9 w-full rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
              bind:value={scheduleType}
            >
              <option value="manual">Manual only</option>
              <option value="interval">Repeat interval</option>
              <option value="daily">Daily at specific time</option>
            </select>
          </div>
          <div>
            {#if scheduleType === "interval"}
              <div class="flex items-center gap-1.5">
                <Input type="number" min="60" bind:value={intervalSeconds} class="text-sm" />
                <span class="text-xs text-muted-foreground">sec</span>
              </div>
            {:else if scheduleType === "daily"}
              <Input type="time" bind:value={dailyTime} class="text-sm" />
            {/if}
          </div>
        </div>
      </div>

      <div class="space-y-3 rounded-lg border p-3 bg-muted/20">
        <div class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">Options & Filters</div>
        <div class="grid grid-cols-2 gap-3 text-sm">
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={dryRun} class="rounded border-input text-primary" />
            Dry Run
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={allowDeletes} class="rounded border-input text-primary" />
            Allow Deletes
          </label>
        </div>

        {#if direction === "sync" && !allowDeletes}
          <p class="text-xs text-muted-foreground">
            Deletion safety is on: sync jobs run with <code class="font-mono">--max-delete 0</code> and
            abort if rclone would delete anything from the destination.
          </p>
        {:else if direction === "sync"}
          <p class="text-xs text-destructive">
            Deletion safety is off: extra files in the destination will be removed to mirror the source.
          </p>
        {:else if direction === "move"}
          <p class="text-xs text-destructive">
            Move jobs delete files from the source after a successful transfer.
          </p>
        {/if}

        <div class="space-y-1">
          <Label for="bandwidth">Bandwidth Limit (optional)</Label>
          <Input id="bandwidth" bind:value={bandwidth} placeholder="e.g. 10M, 500k" class="text-sm" />
        </div>

        <div class="space-y-1">
          <Label for="excludes">Exclude Patterns (one per line)</Label>
          <textarea
            id="excludes"
            rows="2"
            class="flex w-full rounded-md border border-input bg-transparent px-3 py-2 text-xs shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring font-mono"
            placeholder=".git/**&#10;node_modules/**"
            bind:value={excludes}
          ></textarea>
        </div>
      </div>

      <Dialog.Footer>
        <Button variant="outline" type="button" onclick={() => (open = false)}>Cancel</Button>
        <Button type="submit" disabled={saving}>
          {saving ? "Saving…" : job ? "Update Job" : "Create Job"}
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
