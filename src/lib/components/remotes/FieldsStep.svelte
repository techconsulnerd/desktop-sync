<script lang="ts">
  import {
    defaultValues,
    schemaFor,
    type Provider,
  } from "$lib/providers";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";

  let {
    provider,
    showNameField = true,
    onBack,
    onDone,
  }: {
    provider: Provider;
    showNameField?: boolean;
    onBack?: () => void;
    onDone: (payload: {
      name: string;
      remoteType: string;
      parameters: Record<string, string>;
    }) => void;
  } = $props();

  // The wizard remounts this component per provider (`{#key provider.id}`),
  // so these initializers are intentionally one-shot.
  // svelte-ignore state_referenced_locally
  let values = $state<Record<string, string>>(defaultValues(provider));
  // svelte-ignore state_referenced_locally
  let pairs = $state<Array<{ key: string; value: string }>>(
    provider.allowKeyValue ? [{ key: "", value: "" }] : [],
  );
  let errors = $state<Record<string, string>>({});
  let pairErrors = $state<Record<number, string>>({});

  function addPair() {
    pairs = [...pairs, { key: "", value: "" }];
  }

  function removePair(index: number) {
    const next: Record<number, string> = {};
    for (const [k, v] of Object.entries(pairErrors)) {
      const i = Number(k);
      if (i === index) continue;
      next[i < index ? i : i - 1] = v;
    }
    pairErrors = next;
    pairs = pairs.filter((_, i) => i !== index);
  }

  function collectParameters(): Record<string, string> {
    const parameters: Record<string, string> = {};
    for (const field of provider.fields) {
      const value = (values[field.key] ?? "").trim();
      if (value !== "") parameters[field.key] = value;
    }
    for (const pair of pairs) {
      const key = pair.key.trim();
      if (!key) continue;
      // Reserved keys must not be smuggled in through the custom editor.
      if (key === "name" || key === "type" || key === "token") continue;
      parameters[key] = pair.value;
    }
    return parameters;
  }

  function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const name = (values.name ?? "").trim();
    const remoteType = provider.id === "custom" ? (values._customType ?? "").trim() : provider.id;

    const collected: Record<string, string> = { name };
    for (const field of provider.fields) {
      collected[field.key] = values[field.key] ?? "";
    }
    if (provider.id === "custom") collected._customType = remoteType;
    for (const pair of pairs) {
      const key = pair.key.trim();
      if (key) collected[`kv:${key}`] = pair.value;
    }

    const result = schemaFor(provider).safeParse(collected);

    const nextErrors: Record<string, string> = {};
    if (!result.success) {
      for (const issue of result.error.issues) {
        const path = issue.path[0];
        if (typeof path === "string" && !(path in nextErrors)) {
          nextErrors[path] = issue.message;
        }
      }
    }

    const nextPairErrors: Record<number, string> = {};
    const seenKeys = new Set<string>();
    pairs.forEach((pair, index) => {
      const key = pair.key.trim();
      if (!key) {
        if (pair.value.trim() !== "") nextPairErrors[index] = "Key is required";
        return;
      }
      if (!/^[a-z0-9_]+$/i.test(key)) {
        nextPairErrors[index] = "Keys may contain letters, digits and '_' only";
        return;
      }
      if (["name", "type", "token"].includes(key.toLowerCase())) {
        nextPairErrors[index] = `Key "${key}" is reserved`;
        return;
      }
      if (seenKeys.has(key.toLowerCase())) {
        nextPairErrors[index] = "Duplicate key";
        return;
      }
      seenKeys.add(key.toLowerCase());
    });

    errors = nextErrors;
    pairErrors = nextPairErrors;

    const blocked =
      Object.keys(nextErrors).length > 0 || Object.keys(nextPairErrors).length > 0;
    if (!blocked) {
      onDone({ name, remoteType, parameters: collectParameters() });
    } else if (nextErrors["name"]) {
      document.querySelector<HTMLInputElement>("input[name='wizard-remote-name']")?.focus();
    }
  }

  const labelClass = "text-sm leading-none font-medium select-none";
  const inputClass = "flex h-9 w-full rounded-md border bg-transparent px-3 py-1 text-sm shadow-xs transition-colors placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 disabled:cursor-not-allowed disabled:opacity-50";
</script>

<form class="min-w-0 space-y-4" onsubmit={handleSubmit}>
  {#if showNameField}
    <div class="space-y-2">
      <Label class={labelClass} for="wizard-remote-name">Remote name</Label>
      <Input
        id="wizard-remote-name"
        name="wizard-remote-name"
        autocomplete="off"
        placeholder="e.g. gdrive, nas, backup"
        bind:value={values.name}
        class={errors["name"] ? "border-destructive" : ""}
      />
      {#if errors["name"]}
        <p class="text-destructive text-xs">{errors["name"]}</p>
      {/if}
    </div>
  {/if}

  {#each provider.fields as field (field.key)}
    <div class="space-y-2">
      <Label class={labelClass} for={`wizard-${field.key}`}>
        {field.label}
        {#if field.required}<span class="text-destructive">*</span>{/if}
      </Label>
      {#if field.kind === "select"}
        <select id={`wizard-${field.key}`} bind:value={values[field.key]} class={inputClass}>
          {#each field.options ?? [] as option (option.value)}
            <option value={option.value}>{option.label}</option>
          {/each}
        </select>
      {:else if field.kind === "password"}
        <Input
          id={`wizard-${field.key}`}
          type="password"
          autocomplete="off"
          placeholder={field.placeholder}
          bind:value={values[field.key]}
          class={errors[field.key] ? "border-destructive" : ""}
        />
      {:else}
        <Input
          id={`wizard-${field.key}`}
          type={field.kind === "number" ? "text" : field.kind}
          inputmode={field.kind === "number" ? "numeric" : undefined}
          autocomplete="off"
          placeholder={field.placeholder}
          bind:value={values[field.key]}
          class={errors[field.key] ? "border-destructive" : ""}
        />
      {/if}
      {#if errors[field.key]}
        <p class="text-destructive text-xs">{errors[field.key]}</p>
      {:else if field.description}
        <p class="text-muted-foreground text-xs">{field.description}</p>
      {/if}
    </div>
  {/each}

  {#if provider.id === "custom"}
    <div class="space-y-2">
      <Label class={labelClass} for="wizard-custom-type">
        rclone type
        <span class="text-destructive">*</span>
      </Label>
      <Input
        id="wizard-custom-type"
        autocomplete="off"
        placeholder="e.g. onedrive"
        bind:value={values._customType}
        class={errors["_customType"] ? "border-destructive" : ""}
      />
      {#if errors["_customType"]}
        <p class="text-destructive text-xs">{errors["_customType"]}</p>
      {:else}
        <p class="text-muted-foreground text-xs">Lowercase rclone backend name, e.g. "onedrive".</p>
      {/if}
    </div>
  {/if}

  {#if provider.allowKeyValue}
    <div class="space-y-2">
      <Label class={labelClass}>Extra parameters</Label>
      <p class="text-muted-foreground text-xs">
        Additional key/value parameters passed straight to rclone (for fields not listed above).
      </p>
      {#each pairs as pair, index (index)}
        <div class="space-y-1">
          <div class="flex min-w-0 items-center gap-2">
            <Input
              placeholder="key"
              autocomplete="off"
              bind:value={pair.key}
              class="{pairErrors[index] ? 'border-destructive' : ''} w-1/3 min-w-0"
            />
            <Input
              placeholder="value"
              autocomplete="off"
              bind:value={pair.value}
              class="min-w-0 flex-1"
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              class="shrink-0"
              onclick={() => removePair(index)}
            >
              Remove
            </Button>
          </div>
          {#if pairErrors[index]}
            <p class="text-destructive text-xs">{pairErrors[index]}</p>
          {/if}
        </div>
      {/each}
      <Button type="button" variant="outline" size="sm" onclick={addPair}>Add parameter</Button>
    </div>
  {/if}

  <div class="flex items-center justify-end gap-2 pt-2">
    {#if onBack}
      <Button type="button" variant="outline" onclick={onBack}>Back</Button>
    {/if}
    <Button type="submit">Continue</Button>
  </div>
</form>
