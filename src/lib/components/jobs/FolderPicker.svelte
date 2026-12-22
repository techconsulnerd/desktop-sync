<script lang="ts">
  import { onMount } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { listRemotes, browseFolder } from "../../api";
  import { isTauri } from "../../tauri";
  import type { RemoteSummary, FolderEntry } from "../../types";
  import { Button } from "../ui/button";
  import { Input } from "../ui/input";
  import * as Dialog from "../ui/dialog";

  let {
    value = $bindable(""),
    label = "Path",
  }: {
    value: string;
    label?: string;
  } = $props();

  let pickerOpen = $state(false);
  let remotes = $state<RemoteSummary[]>([]);
  let selectedRemote = $state("");
  let currentPath = $state("");
  let entries = $state<FolderEntry[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);

  let selectedRemoteType = $derived(
    remotes.find((remote) => remote.name === selectedRemote)?.remoteType ?? "",
  );

  onMount(() => {
    void loadRemotes();
  });

  async function loadRemotes() {
    try {
      remotes = await listRemotes();
      if (!selectedRemote && remotes.length > 0) {
        // parse from current value if exists
        parseInitialValue();
      }
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  function parseInitialValue() {
    if (value && value.includes(":")) {
      const parts = value.split(":");
      selectedRemote = parts[0];
      currentPath = parts.slice(1).join(":");
    } else if (remotes.length > 0) {
      selectedRemote = remotes[0].name;
      currentPath = "";
    }
  }

  async function navigate(path: string) {
    if (!selectedRemote) return;
    loading = true;
    currentPath = path;
    error = null;
    try {
      entries = await browseFolder(`${selectedRemote}:`, path);
    } catch (err) {
      entries = [];
      error = err instanceof Error ? err.message : String(err);
    } finally {
      loading = false;
    }
  }

  async function browseLocal() {
    if (!isTauri()) {
      error = "The local folder picker is only available in the desktop app.";
      return;
    }
    try {
      const picked = await openDialog({ directory: true, multiple: false });
      if (typeof picked === "string") {
        const path = picked.replace(/\\/g, "/");
        currentPath = path;
        entries = await browseFolder(`${selectedRemote}:`, path);
        error = null;
      }
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  function handleRemoteChange(name: string) {
    selectedRemote = name;
    currentPath = "";
    void navigate("");
  }

  function handleOpenPicker() {
    parseInitialValue();
    pickerOpen = true;
    if (selectedRemote) {
      void navigate(currentPath);
    }
  }

  function handleSelect() {
    value = `${selectedRemote}:${currentPath}`;
    pickerOpen = false;
  }

  function goUp() {
    const trimmed = currentPath.replace(/\/$/, "");
    const lastSlash = trimmed.lastIndexOf("/");
    if (lastSlash === -1) {
      void navigate("");
    } else {
      void navigate(trimmed.substring(0, lastSlash));
    }
  }
</script>

<div class="space-y-1">
  <div class="flex items-center justify-between">
    <span class="text-xs font-medium text-foreground">{label}</span>
  </div>
  <div class="flex items-center gap-2">
    <Input bind:value placeholder="e.g. gdrive:backup or local:/data" class="font-mono text-xs" />
    <Button variant="outline" size="sm" type="button" onclick={handleOpenPicker}>Browse</Button>
  </div>
</div>

<Dialog.Root bind:open={pickerOpen}>
  <!-- minmax(0,1fr) keeps the grid track from expanding to fit long filenames,
       and min-w-0 lets the header/body/footer shrink inside the dialog. -->
  <Dialog.Content class="sm:max-w-md grid-cols-[minmax(0,1fr)] [&>*]:min-w-0">
    <Dialog.Header>
      <Dialog.Title>Browse Storage</Dialog.Title>
      <Dialog.Description>Select a remote and folder.</Dialog.Description>
    </Dialog.Header>

    <div class="space-y-3 py-2">
      <div class="flex items-center gap-2">
        <label for="remote-select" class="text-xs font-medium shrink-0">Remote:</label>
        <select
          id="remote-select"
          class="flex h-9 w-full min-w-0 rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
          value={selectedRemote}
          onchange={(e) => handleRemoteChange((e.target as HTMLSelectElement).value)}
        >
          {#each remotes as r (r.name)}
            <option value={r.name}>{r.name} ({r.remoteType})</option>
          {/each}
        </select>
        {#if selectedRemoteType === "local"}
          <Button variant="outline" size="sm" type="button" class="shrink-0" onclick={browseLocal}>
            Local…
          </Button>
        {/if}
      </div>

      {#if error}
        <div class="min-w-0 rounded-md border border-destructive/40 bg-destructive/5 px-2 py-1 text-xs text-destructive break-words">
          {error}
        </div>
      {/if}

      <div class="flex items-center gap-2 text-xs">
        <Button variant="outline" size="sm" type="button" disabled={!currentPath} onclick={goUp}>
          ↑ Up
        </Button>
        <span class="min-w-0 truncate font-mono text-muted-foreground">/{currentPath}</span>
      </div>

      <div class="h-48 overflow-y-auto rounded-md border p-1 text-sm">
        {#if loading}
          <div class="p-4 text-center text-xs text-muted-foreground">Loading folders…</div>
        {:else if entries.length === 0}
          <div class="p-4 text-center text-xs text-muted-foreground">No subdirectories found.</div>
        {:else}
          <div class="flex flex-col gap-0.5">
            {#each entries as entry (entry.path)}
              {#if entry.isDir}
                <button
                  type="button"
                  class="flex items-center gap-2 rounded px-2 py-1 text-left text-xs hover:bg-accent"
                  onclick={() => navigate(entry.path)}
                >
                  <span class="text-muted-foreground">📁</span>
                  <span class="truncate">{entry.name}</span>
                </button>
              {:else}
                <div class="flex items-center gap-2 px-2 py-1 text-xs text-muted-foreground opacity-60">
                  <span>📄</span>
                  <span class="truncate">{entry.name}</span>
                </div>
              {/if}
            {/each}
          </div>
        {/if}
      </div>
    </div>

    <Dialog.Footer>
      <Button variant="outline" type="button" onclick={() => (pickerOpen = false)}>Cancel</Button>
      <Button type="button" onclick={handleSelect}>Select Current Folder</Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
