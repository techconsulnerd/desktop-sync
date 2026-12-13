import { describe, expect, it } from "vitest";
import { activePageStore } from "./active-page.svelte";

describe("active-page store", () => {
  it("defaults to dashboard", () => {
    expect(activePageStore.current).toBe("dashboard");
  });

  it("switches pages", () => {
    activePageStore.go("jobs");
    expect(activePageStore.current).toBe("jobs");
    expect(activePageStore.selectedJobId).toBeNull();
    activePageStore.goToJob("job-123");
    expect(activePageStore.current).toBe("job-detail");
    expect(activePageStore.selectedJobId).toBe("job-123");
    activePageStore.go("dashboard");
    expect(activePageStore.current).toBe("dashboard");
    expect(activePageStore.selectedJobId).toBeNull();
  });
});
