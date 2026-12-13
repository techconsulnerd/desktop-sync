<script lang="ts">
  import { activePageStore } from "../stores/active-page.svelte";
  import type { Page } from "../types";

  const items: { page: Page; label: string }[] = [
    { page: "dashboard", label: "Dashboard" },
    { page: "remotes", label: "Remotes" },
    { page: "jobs", label: "Sync Jobs" },
    { page: "activity", label: "Activity" },
    { page: "settings", label: "Settings" },
  ];
</script>

<aside class="flex w-56 shrink-0 flex-col border-r bg-card p-4">
  <div class="mb-6 px-2 text-lg font-semibold tracking-tight">Desktop Sync</div>
  <nav class="flex flex-col gap-1">
    {#each items as item (item.page)}
      <button
        type="button"
        class="rounded-md px-3 py-2 text-left text-sm capitalize transition-colors hover:bg-accent {activePageStore.current === item.page
          ? 'bg-accent font-medium text-accent-foreground'
          : 'text-muted-foreground'}"
        onclick={() => activePageStore.go(item.page)}
      >
        {item.label}
      </button>
    {/each}
  </nav>
</aside>
