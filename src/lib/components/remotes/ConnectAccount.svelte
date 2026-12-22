<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import type { Provider } from "$lib/providers";
  import { Button } from "$lib/components/ui/button";
  import * as Alert from "$lib/components/ui/alert";

  let {
    provider,
    token = null,
    authInProgress = false,
    error = "",
    authUrl = null,
    openFailed = false,
    onStart,
    onCancel,
    onRetryOpen,
  }: {
    provider: Provider;
    /** OAuth token already captured by an earlier attempt. */
    token?: string | null;
    /** True while an "rclone authorize" process is listening for the token. */
    authInProgress?: boolean;
    /** Last authorization failure or cancellation message; empty when none. */
    error?: string;
    /** Local consent link printed by rclone; shown when the browser cannot open. */
    authUrl?: string | null;
    /** True when re-opening the consent link from the UI also failed. */
    openFailed?: boolean;
    onStart: () => void;
    onCancel: () => void;
    onRetryOpen: () => void;
  } = $props();

  let copied = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  onDestroy(() => {
    if (copiedTimer !== null) clearTimeout(copiedTimer);
  });

  async function copyLink() {
    if (authUrl === null) return;
    try {
      await navigator.clipboard.writeText(authUrl);
      copied = true;
      if (copiedTimer !== null) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = false), 1500);
    } catch {
      copied = false;
    }
  }

  // Launch the single OAuth flow as soon as this panel first appears. A held
  // token or an in-flight attempt (e.g. after a Back round-trip to the fields
  // step) must never re-spawn the browser.
  onMount(() => {
    if (token === null && !authInProgress) onStart();
  });
</script>

<div class="min-w-0 space-y-4">
  <div class="space-y-1">
    <h3 class="font-medium">Connect {provider.label}</h3>
    <p class="text-muted-foreground text-sm">
      A browser window should open to complete the {provider.label} sign-in. If it does
      not, use the link shown below. The token stays local to rclone's configuration.
    </p>
  </div>

  {#if token !== null}
    <Alert.Root>
      <Alert.Title>Connected</Alert.Title>
      <Alert.Description>Token received. You can create the remote now.</Alert.Description>
    </Alert.Root>
  {:else if authInProgress}
    <Alert.Root>
      <Alert.Title>Waiting for authorization…</Alert.Title>
      <Alert.Description>
        Complete the sign-in in the browser window. The request times out after 5 minutes.
      </Alert.Description>
    </Alert.Root>
    {#if authUrl !== null}
      <div class="min-w-0 space-y-2 rounded-md border px-3 py-2">
        <p class="text-muted-foreground text-xs">
          {openFailed
            ? "Your browser could not be opened automatically. Open this link manually:"
            : "If a browser window did not open, use this link:"}
        </p>
        <code class="block text-xs break-all">{authUrl}</code>
        <div class="flex items-center gap-2">
          <Button type="button" size="sm" variant="outline" onclick={onRetryOpen}>
            Open browser
          </Button>
          <Button type="button" size="sm" variant="outline" onclick={copyLink}>
            {copied ? "Copied" : "Copy link"}
          </Button>
        </div>
      </div>
    {/if}
    <div class="flex flex-wrap items-center justify-between gap-2">
      <Button type="button" variant="outline" class="shrink-0" onclick={onCancel}>
        Cancel authorization
      </Button>
      <span class="text-muted-foreground flex min-w-0 items-center gap-2 text-xs">
        <span class="inline-block size-2 shrink-0 animate-pulse rounded-full bg-primary"></span>
        <span class="min-w-0 break-words">listening for the token…</span>
      </span>
    </div>
  {:else if error}
    <Alert.Root variant="destructive">
      <Alert.Title>Authorization failed</Alert.Title>
      <Alert.Description>{error}</Alert.Description>
    </Alert.Root>
    <div class="flex items-center justify-end">
      <Button type="button" onclick={onStart}>Start authorization</Button>
    </div>
  {:else}
    <Alert.Root>
      <Alert.Title>Not connected</Alert.Title>
      <Alert.Description>Complete the {provider.label} sign-in to create this remote.</Alert.Description>
    </Alert.Root>
    <div class="flex items-center justify-end">
      <Button type="button" onclick={onStart}>Start authorization</Button>
    </div>
  {/if}
</div>
