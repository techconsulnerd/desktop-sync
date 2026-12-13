<script lang="ts">
  import { Badge } from "$lib/components/ui/badge";
  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";
  import { errorCountLabel, formatErrorLines } from "$lib/errors";
  import type { RunError } from "$lib/types";

  interface Props {
    /** Chronological error list; the newest entry drives the inline preview. */
    errors?: RunError[];
    /** rclone's total error counter, when it is only partially captured. */
    total?: number;
    /** "status" renders the boxed notice for the Current Status card, "row" a
     * compact variant for run history rows. */
    variant?: "status" | "row";
  }

  let { errors = [], total, variant = "row" }: Props = $props();

  let open = $state(false);
  let copied = $state(false);

  const latest = $derived(errors.length > 0 ? errors[errors.length - 1] : null);
  const details = $derived([...errors].reverse());
  const copyText = $derived(formatErrorLines(details));

  async function copyAll(): Promise<void> {
    try {
      await navigator.clipboard.writeText(copyText);
    } catch {
      // Clipboard access can be denied; users can still select the text below.
      return;
    }
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  function formatTime(at: string | undefined): string {
    if (!at) return "";
    const date = new Date(at);
    return Number.isNaN(date.getTime()) ? at : date.toLocaleTimeString();
  }
</script>

{#if latest}
  <button
    type="button"
    onclick={() => (open = true)}
    class={variant === "status"
      ? "w-full rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-left transition-colors hover:bg-destructive/10"
      : "mt-1 block w-full rounded-sm text-left"}
  >
    <span class="flex items-center justify-between gap-2">
      <Badge variant="destructive" class="px-1.5 py-0 text-[10px] shrink-0">
        {errorCountLabel(errors.length, total)}
      </Badge>
      <span class="shrink-0 text-[10px] font-medium uppercase tracking-wide text-destructive/70">
        Details
      </span>
    </span>
    <span class="mt-1 block line-clamp-2 break-words font-mono text-xs text-destructive">
      {latest.message}
    </span>
  </button>

  <Dialog.Root bind:open>
    <Dialog.Content class="max-h-[85vh] overflow-hidden [&>*]:min-w-0">
      <Dialog.Header>
        <Dialog.Title>Run errors</Dialog.Title>
        <Dialog.Description>
          Errors captured during this run, newest first.
          {#if (total ?? 0) > errors.length}
            rclone kept only recent failures in memory; {total} errors were counted for this run.
          {/if}
        </Dialog.Description>
      </Dialog.Header>

      <div class="max-h-[50vh] space-y-1 overflow-y-auto rounded-md border bg-muted/30 p-2">
        {#each details as entry, index (index)}
          <div class="border-b py-1.5 last:border-b-0">
            {#if entry.path}
              <code class="break-all text-[11px] text-muted-foreground">{entry.path}</code>
            {/if}
            <div class="flex items-start justify-between gap-3">
              <p class="break-words font-mono text-xs whitespace-pre-wrap select-text">
                {entry.message}
              </p>
              {#if formatTime(entry.at)}
                <span class="shrink-0 pt-0.5 text-[10px] text-muted-foreground">
                  {formatTime(entry.at)}
                </span>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <Dialog.Footer>
        <Button variant="outline" size="sm" onclick={copyAll}>
          {copied ? "Copied ✓" : "Copy all"}
        </Button>
      </Dialog.Footer>
    </Dialog.Content>
  </Dialog.Root>
{/if}
