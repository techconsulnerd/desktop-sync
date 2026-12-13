<script lang="ts">
  import Sidebar from "./lib/components/Sidebar.svelte";
  import Dashboard from "./lib/pages/Dashboard.svelte";
  import Remotes from "./lib/pages/Remotes.svelte";
  import Jobs from "./lib/pages/Jobs.svelte";
  import JobDetail from "./lib/pages/JobDetail.svelte";
  import Activity from "./lib/pages/Activity.svelte";
  import Settings from "./lib/pages/Settings.svelte";
  import { Toaster } from "$lib/components/ui/sonner";
  import { activePageStore } from "./lib/stores/active-page.svelte";
</script>

<Toaster position="bottom-right" />
<div class="flex h-screen bg-background text-foreground">
  <Sidebar />
  <main class="flex-1 overflow-y-auto p-6">
    {#if activePageStore.current === "dashboard"}
      <Dashboard />
    {:else if activePageStore.current === "remotes"}
      <Remotes />
    {:else if activePageStore.current === "jobs"}
      <Jobs />
    {:else if activePageStore.current === "job-detail"}
      <JobDetail />
    {:else if activePageStore.current === "activity"}
      <Activity />
    {:else if activePageStore.current === "settings"}
      <Settings />
    {/if}
  </main>
</div>
