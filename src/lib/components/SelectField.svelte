<script lang="ts">
  import * as Select from "$lib/components/ui/select";
  import { cn } from "$lib/utils";

  type SelectOption = { value: string; label: string };

  let {
    value = $bindable(""),
    options,
    id,
    class: className,
    placeholder = "Select…",
    disabled = false,
    onValueChange,
  }: {
    value?: string;
    options: ReadonlyArray<SelectOption>;
    id?: string;
    class?: string;
    placeholder?: string;
    disabled?: boolean;
    onValueChange?: (value: string) => void;
  } = $props();

  const selectedLabel = $derived(
    options.find((option) => option.value === value)?.label,
  );
</script>

<Select.Root
  type="single"
  bind:value={value as never}
  {disabled}
  onValueChange={(next) => {
    if (next) onValueChange?.(next);
  }}
>
  <Select.Trigger {id} type="button" class={cn("w-full", className)}>
    <span data-slot="select-value" class="line-clamp-1">
      {#if selectedLabel}
        {selectedLabel}
      {:else}
        <span class="text-muted-foreground">{placeholder}</span>
      {/if}
    </span>
  </Select.Trigger>
  <Select.Content>
    {#each options as option (option.value)}
      <Select.Item value={option.value} label={option.label} />
    {/each}
  </Select.Content>
</Select.Root>
