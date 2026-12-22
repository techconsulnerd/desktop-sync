<script lang="ts">
  import {
    cancelRemoteAuthorize,
    createRemote,
    openExternalUrl,
    remoteAuthorize,
  } from "$lib/api";
  import { listenAuthUrl } from "$lib/events";
  import { isSecretKey, providers, type Provider } from "$lib/providers";
  import { toast } from "svelte-sonner";

  import FieldsStep from "./FieldsStep.svelte";
  import ConnectAccount from "./ConnectAccount.svelte";

  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";

  let {
    open = $bindable(false),
    onCreated,
  }: {
    open?: boolean;
    onCreated?: () => void;
  } = $props();

  type Step = "provider" | "fields" | "review";

  type Draft = {
    name: string;
    remoteType: string;
    parameters: Record<string, string>;
  };

  /**
   * One OAuth authorization per wizard run. The wizard owns the in-flight
   * request so navigating Back and forth around the review step can neither
   * restart it nor drop a captured token. The key scopes the attempt to the
   * provider plus the optional OAuth client credentials from the form.
   */
  type AuthAttempt = {
    key: string;
    requestId: string;
  };

  let step = $state<Step>("provider");
  let provider = $state<Provider | null>(null);
  let draft = $state<Draft | null>(null);
  let oauthToken = $state<string | null>(null);
  let attempt = $state<AuthAttempt | null>(null);
  let authError = $state("");
  let authUrl = $state<string | null>(null);
  let openFailed = $state(false);
  let creating = $state(false);

  function reset() {
    step = "provider";
    provider = null;
    draft = null;
    oauthToken = null;
    attempt = null;
    authError = "";
    authUrl = null;
    openFailed = false;
    creating = false;
  }

  async function handleOpenChange(next: boolean) {
    open = next;
    if (!next) {
      // Cancel a pending OAuth request before discarding its state.
      if (attempt) void cancelRemoteAuthorize(attempt.requestId).catch(() => {});
      reset();
    }
  }

  function oauthAttemptKey(): string {
    if (!provider || !draft) return "";
    const clientId = (draft.parameters["client_id"] ?? "").trim();
    const clientSecret = (draft.parameters["client_secret"] ?? "").trim();
    return `${provider.id}|${clientId}|${clientSecret}`;
  }

  function discardAttempt() {
    if (attempt) void cancelRemoteAuthorize(attempt.requestId).catch(() => {});
    attempt = null;
    oauthToken = null;
    authError = "";
    authUrl = null;
    openFailed = false;
  }

  function chooseProvider(selected: Provider) {
    provider = selected;
    discardAttempt();
    step = "fields";
  }

  function fieldsDone(payload: Draft) {
    draft = payload;
    if (attempt !== null && attempt.key !== oauthAttemptKey()) {
      // OAuth client credentials changed while an attempt was running. The
      // token from a stale consent would not match the stored configuration.
      discardAttempt();
    }
    step = "review";
  }

  function backToFields() {
    // Keep oauthToken and any in-flight attempt: both survive a Back
    // round-trip so the browser never has to be authorized twice.
    step = "fields";
  }

  // The backend emits the consent URL as soon as rclone prints it, even when
  // the OS browser opener fails. Keep it so the user can open it manually.
  $effect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listenAuthUrl((event) => {
      if (disposed || attempt === null) return;
      if (event.requestId !== attempt.requestId && event.requestId !== "*") return;
      authUrl = event.url;
      openFailed = false;
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
      unlisten = null;
    };
  });

  async function retryOpen() {
    if (authUrl === null) return;
    try {
      await openExternalUrl(authUrl);
      openFailed = false;
    } catch {
      openFailed = true;
    }
  }

  async function startAuth() {
    if (!provider || !draft) return;
    if (oauthToken !== null || attempt !== null) return; // at most one attempt per run
    const requestId = crypto.randomUUID();
    attempt = { key: oauthAttemptKey(), requestId };
    authError = "";
    authUrl = null;
    openFailed = false;
    try {
      const clientId = draft.parameters["client_id"]?.trim() ?? "";
      const clientSecret = draft.parameters["client_secret"]?.trim() ?? "";
      const result = await remoteAuthorize(
        provider.id,
        requestId,
        clientId || undefined,
        clientSecret || undefined,
      );
      if (attempt?.requestId !== requestId) return; // superseded or cancelled meanwhile
      attempt = null;
      oauthToken = result.token;
      authUrl = null;
      openFailed = false;
    } catch (error) {
      if (attempt?.requestId !== requestId) return;
      attempt = null;
      authUrl = null;
      authError = error instanceof Error ? error.message : String(error);
    }
  }

  async function cancelAuth() {
    const id = attempt?.requestId;
    if (!id) return;
    try {
      await cancelRemoteAuthorize(id);
    } catch {
      // Ignore; the pending request path also handles a lost cancellation.
    }
    if (attempt?.requestId === id) {
      attempt = null;
      authUrl = null;
      authError = "Authorization cancelled.";
    }
  }

  function assembledParameters(): Record<string, string> {
    const parameters = { ...(draft?.parameters ?? {}) };
    if (oauthToken !== null) parameters.token = oauthToken;
    return parameters;
  }

  async function submit() {
    if (!draft) return;
    creating = true;
    try {
      await createRemote(draft.name, draft.remoteType, assembledParameters());
      toast.success(`Remote "${draft.name}" created`);
      open = false;
      reset();
      onCreated?.();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      toast.error("Create remote failed", { description: message });
    } finally {
      creating = false;
    }
  }

  const providerGrid = providers;
</script>

<Dialog.Root bind:open onOpenChange={handleOpenChange}>
  <Dialog.Content class="max-w-xl space-y-4">
    <Dialog.Header>
      <Dialog.Title>
        {#if step === "provider"}
          Add a remote
        {:else if provider}
          {provider.label}
        {/if}
      </Dialog.Title>
      <Dialog.Description>
        {#if step === "provider"}
          Choose a storage provider. Most providers need only a few fields.
        {:else if step === "fields"}
          Configure the connection details for this remote.
        {:else if provider?.requiresOAuth}
          Connect your {provider?.label ?? ""} account, review, then create the remote.
        {:else}
          Review and create the remote.
        {/if}
      </Dialog.Description>
    </Dialog.Header>

    {#if step === "provider"}
      <div class="grid min-w-0 gap-2 sm:grid-cols-2">
        {#each providerGrid as item, index (item.id)}
          <Button
            type="button"
            variant="outline"
            class="{index === providerGrid.length - 1 && providerGrid.length % 2 === 1 ? 'col-span-full' : ''} h-auto w-full min-w-0 flex-col items-start justify-start gap-1 p-3 text-left whitespace-normal break-words"
            onclick={() => chooseProvider(item)}
          >
            <span class="text-sm font-medium">{item.label}</span>
            <span class="text-muted-foreground text-xs font-normal">{item.description}</span>
          </Button>
        {/each}
      </div>
    {:else if step === "fields" && provider}
      {#key provider.id}
        <FieldsStep provider={provider} onBack={() => (step = "provider")} onDone={fieldsDone} />
      {/key}
    {:else if step === "review" && draft}
      <div class="min-w-0 space-y-4">
        {#if provider && provider.requiresOAuth}
          <ConnectAccount
            provider={provider}
            token={oauthToken}
            authInProgress={attempt !== null}
            error={authError}
            authUrl={authUrl}
            openFailed={openFailed}
            onStart={startAuth}
            onCancel={cancelAuth}
            onRetryOpen={retryOpen}
          />
        {/if}
        <div class="min-w-0 rounded-md border px-3 py-2 text-sm">
          <div class="flex gap-1">
            <span class="text-muted-foreground shrink-0 text-xs">Name:</span>
            <span class="min-w-0 font-medium break-all">{draft.name}</span>
          </div>
          <div class="flex gap-1">
            <span class="text-muted-foreground shrink-0 text-xs">Type:</span>
            <span class="min-w-0 font-medium break-all">{draft.remoteType}</span>
          </div>
        </div>
        <div class="min-w-0 space-y-1">
          <p class="text-muted-foreground text-xs">Parameters</p>
          <div class="max-h-40 min-w-0 space-y-1 overflow-x-hidden overflow-y-auto rounded-md border px-3 py-2 text-xs">
            {#each Object.entries(draft.parameters) as [key, value], index (index)}
              <div class="flex min-w-0 justify-between gap-4">
                <span class="max-w-[45%] min-w-0 shrink-0 font-mono break-all">{key}</span>
                <span
                  class="{isSecretKey(key)
                    ? 'text-muted-foreground'
                    : ''} min-w-0 text-right font-mono break-all"
                >
                  {isSecretKey(key) ? "••••••••" : value}
                </span>
              </div>
            {:else}
              <span class="text-muted-foreground">None</span>
            {/each}
          </div>
        </div>
        <div class="flex items-center justify-between">
          <Button type="button" variant="outline" onclick={backToFields}>
            Back
          </Button>
          <Button
            type="button"
            disabled={creating || (provider?.requiresOAuth === true && oauthToken === null)}
            onclick={submit}
          >
            {creating ? "Creating…" : "Create remote"}
          </Button>
        </div>
      </div>
    {/if}

  </Dialog.Content>
</Dialog.Root>
