import type { Page } from "../types";

class ActivePageStore {
  current: Page = $state("dashboard");
  selectedJobId: string | null = $state(null);

  go(page: Page) {
    this.current = page;
    this.selectedJobId = null;
  }

  goToJob(jobId: string) {
    this.selectedJobId = jobId;
    this.current = "job-detail";
  }
}

export const activePageStore = new ActivePageStore();
