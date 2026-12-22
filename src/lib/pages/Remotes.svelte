<script lang="ts">
  import { onMount } from "svelte";
  import { listRemotes, deleteRemote, testRemote } from "../api";
  import type { RemoteSummary } from "../types";
  import RemoteWizard from "$lib/components/remotes/RemoteWizard.svelte";

  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { Badge } from "$lib/components/ui/badge";
  import * as AlertDialog from "$lib/components/ui/alert-dialog";
  import { toast } from "svelte-sonner";

  let remotes = $state<RemoteSummary[]>([]);
  let loading = $state(true);
  let testing = $state<Record<string, boolean>>({});
  let results = $state<Record<string, boolean | null>>({});
  let wizardOpen = $state(false);

  let deleteOpen = $state(false);
  let deleting = $state<RemoteSummary | null>(null);
  let deleteBusy = $state(false);

  async function refresh() {
    loading = true;
    try {
      remotes = await listRemotes();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      toast.error("Failed to load remotes", { description: message });
    } finally {
      loading = false;
    }
  }

  async function test(name: string) {
    testing = { ...testing, [name]: true };
    try {
      const ok = await testRemote(name);
      results = { ...results, [name]: ok };
      if (ok) toast.success(`"${name}" reachable`);
      else toast.error(`"${name}" is not reachable`);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      results = { ...results, [name]: false };
      toast.error(`Test failed for "${name}"`, { description: message });
    } finally {
      testing = { ...testing, [name]: false };
    }
  }

  function askDelete(remote: RemoteSummary) {
    deleting = remote;
    deleteOpen = true;
  }

  async function confirmDelete() {
    if (!deleting || deleteBusy) return;
    deleteBusy = true;
    try {
      await deleteRemote(deleting.name);
      toast.success(`Remote "${deleting.name}" deleted`);
      deleteOpen = false;
      await refresh();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      toast.error(`Failed to delete "${deleting.name}"`, { description: message });
    } finally {
      deleteBusy = false;
      deleting = null;
    }
  }

  onMount(() => {
    void refresh();
  });
</script>

<div class="space-y-4">
  <div class="flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Remotes</h1>
      <p class="text-muted-foreground text-sm">Configure storage destinations for your sync jobs.</p>
    </div>
    <Button onclick={() => (wizardOpen = true)}>Add remote</Button>
  </div>

  {#if loading}
    <p class="text-muted-foreground text-sm">Loading…</p>
  {:else if remotes.length === 0}
    <Card.Root>
      <Card.Content class="flex flex-col items-center gap-2 py-10 text-center">
        <p class="font-medium">No remotes configured yet</p>
        <p class="text-muted-foreground max-w-sm text-sm">
          Add a storage provider (e.g. Google Drive, S3, SFTP) to start building sync jobs.
        </p>
        <Button variant="outline" onclick={() => (wizardOpen = true)}>Add your first remote</Button>
      </Card.Content>
    </Card.Root>
  {:else}
    <div class="grid gap-3">
      {#each remotes as remote (remote.name)}
        <Card.Root>
          <Card.Header class="flex-row flex-wrap items-center justify-between gap-2 space-y-0">
            <div class="min-w-0 flex-1 space-y-1">
              <Card.Title class="text-base break-words">{remote.name}</Card.Title>
              <Card.Description class="text-xs break-words" data-testid="remote-type">
                {remote.remoteType}
              </Card.Description>
            </div>
            <div class="flex shrink-0 flex-wrap items-center justify-end gap-2">
              {#if results[remote.name] !== undefined && results[remote.name] !== null}
                {#if results[remote.name]}
                  <Badge>reachable</Badge>
                {:else}
                  <Badge variant="destructive">unreachable</Badge>
                {/if}
              {/if}
              <Button
                variant="outline"
                size="sm"
                disabled={testing[remote.name]}
                onclick={() => test(remote.name)}
              >
                {testing[remote.name] ? "Testing…" : "Test"}
              </Button>
              <Button variant="ghost" size="sm" class="text-destructive" onclick={() => askDelete(remote)}>
                Delete
              </Button>
            </div>
          </Card.Header>
        </Card.Root>
      {/each}
    </div>
  {/if}
</div>

<RemoteWizard bind:open={wizardOpen} onCreated={refresh} />

<AlertDialog.Root bind:open={deleteOpen}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Delete remote "{deleting?.name}"?</AlertDialog.Title>
      <AlertDialog.Description>
        This removes the remote from rclone's configuration. Jobs that use it will fail until
        reconfigured.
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
