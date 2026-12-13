use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::{
    DateTime, Duration as ChronoDuration, Local, LocalResult, NaiveDate, NaiveTime, TimeZone,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::jobs::runner::SharedJobRunner;
use crate::jobs::store::SharedJobStore;
use crate::model::job::{RunTrigger, Schedule, ScheduleInfo, ScheduleSnapshot};
use crate::storage;

/// A run that is more than this late is treated as missed (and skipped unless
/// catch-up is enabled).
const LATE_TOLERANCE_SECS: i64 = 60;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleEntry {
    #[serde(default)]
    schedule_key: String,
    #[serde(default)]
    last_run_at: Option<String>,
    #[serde(default)]
    next_run_at: Option<String>,
}

type ScheduleState = HashMap<String, ScheduleEntry>;

pub struct Scheduler {
    store: SharedJobStore,
    runner: SharedJobRunner,
    state: RwLock<ScheduleState>,
    state_path: PathBuf,
    paused: AtomicBool,
    catch_up_missed: AtomicBool,
}

impl Scheduler {
    pub fn load(store: SharedJobStore, runner: SharedJobRunner, state_path: PathBuf) -> Self {
        let (state, warning) = storage::load_json_or_quarantine::<ScheduleState>(&state_path);
        if let Some(warning) = warning {
            eprintln!("schedule store: {warning}");
        }
        Scheduler {
            store,
            runner,
            state: RwLock::new(state.unwrap_or_default()),
            state_path,
            paused: AtomicBool::new(false),
            catch_up_missed: AtomicBool::new(false),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn toggle_paused(&self) -> bool {
        let next = !self.is_paused();
        self.set_paused(next);
        next
    }

    pub fn set_catch_up_missed(&self, enabled: bool) {
        self.catch_up_missed.store(enabled, Ordering::SeqCst);
    }

    pub async fn run(&self) {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            if let Err(error) = self.tick_at(Local::now()).await {
                eprintln!("scheduler: {error}");
            }
        }
    }

    /// Returns the ids of the jobs that were dispatched.
    pub async fn tick_at(&self, now: DateTime<Local>) -> Result<Vec<String>, AppError> {
        if self.is_paused() {
            return Ok(Vec::new());
        }

        let jobs = self.store.list().await;
        let mut changed = false;
        let mut due = Vec::new();

        {
            let mut state = self.state.write().await;
            let ids: HashSet<String> = jobs.iter().map(|job| job.id.clone()).collect();
            let before = state.len();
            state.retain(|id, _| ids.contains(id));
            if state.len() != before {
                changed = true;
            }

            for job in &jobs {
                if !job.enabled {
                    continue;
                }

                let key = schedule_key(&job.schedule);
                let stale = state
                    .get(&job.id)
                    .map(|entry| entry.schedule_key != key)
                    .unwrap_or(true);
                if stale {
                    let entry = state.entry(job.id.clone()).or_default();
                    entry.schedule_key = key;
                    entry.next_run_at =
                        next_run_after(&job.schedule, now).map(|at| at.to_rfc3339());
                    changed = true;
                }

                let next_run = state
                    .get(&job.id)
                    .and_then(|entry| entry.next_run_at.clone());
                let Some(next_run) = next_run else {
                    continue;
                };

                let Ok(next_at) =
                    DateTime::parse_from_rfc3339(&next_run).map(|at| at.with_timezone(&Local))
                else {
                    if let Some(entry) = state.get_mut(&job.id) {
                        entry.next_run_at =
                            next_run_after(&job.schedule, now).map(|at| at.to_rfc3339());
                    }
                    changed = true;
                    continue;
                };

                if next_at > now {
                    continue;
                }

                let late_seconds = now.signed_duration_since(next_at).num_seconds();
                let missed = late_seconds > LATE_TOLERANCE_SECS
                    && !self.catch_up_missed.load(Ordering::SeqCst);

                if let Some(entry) = state.get_mut(&job.id) {
                    entry.next_run_at =
                        next_run_after(&job.schedule, now).map(|at| at.to_rfc3339());
                }
                changed = true;

                if !missed {
                    due.push(job.clone());
                }
            }
        }

        let mut dispatched = Vec::new();
        for job in due {
            if self.runner.is_job_active(&job.id).await {
                continue;
            }
            match self.runner.run(&job, RunTrigger::Scheduled).await {
                Ok(_) => {
                    let mut state = self.state.write().await;
                    if let Some(entry) = state.get_mut(&job.id) {
                        entry.last_run_at = Some(now.to_rfc3339());
                    }
                    dispatched.push(job.id);
                    changed = true;
                }
                Err(error) => {
                    eprintln!("scheduler: could not start '{}': {error}", job.name);
                }
            }
        }

        if changed {
            self.persist().await?;
        }
        Ok(dispatched)
    }

    /// Ensures every scheduled job has a persisted next-run entry and returns
    /// the current snapshot. Used by the Dashboard and settings UI.
    pub async fn snapshot(&self) -> Result<ScheduleSnapshot, AppError> {
        let now = Local::now();
        let jobs = self.store.list().await;
        let mut changed = false;

        let info = {
            let mut state = self.state.write().await;
            let ids: HashSet<String> = jobs.iter().map(|job| job.id.clone()).collect();
            let before = state.len();
            state.retain(|id, _| ids.contains(id));
            if state.len() != before {
                changed = true;
            }

            let mut info = Vec::new();
            for job in jobs
                .iter()
                .filter(|job| !matches!(job.schedule, Schedule::Manual))
            {
                let key = schedule_key(&job.schedule);
                let stale = state
                    .get(&job.id)
                    .map(|entry| entry.schedule_key != key)
                    .unwrap_or(true);
                if stale {
                    let entry = state.entry(job.id.clone()).or_default();
                    entry.schedule_key = key;
                    entry.next_run_at =
                        next_run_after(&job.schedule, now).map(|at| at.to_rfc3339());
                    changed = true;
                }
                let entry = state.entry(job.id.clone()).or_default();
                info.push(ScheduleInfo {
                    job_id: job.id.clone(),
                    next_run_at: entry.next_run_at.clone(),
                    last_run_at: entry.last_run_at.clone(),
                });
            }
            info
        };

        if changed {
            self.persist().await?;
        }

        Ok(ScheduleSnapshot {
            paused: self.is_paused(),
            jobs: info,
        })
    }

    async fn persist(&self) -> Result<(), AppError> {
        let state = { self.state.read().await.clone() };
        storage::atomic_write_json(&self.state_path, &state)
            .await
            .map_err(|error| AppError::Job(error.to_string()))
    }
}

pub type SharedScheduler = Arc<Scheduler>;

fn schedule_key(schedule: &Schedule) -> String {
    match schedule {
        Schedule::Manual => "manual".to_string(),
        Schedule::Interval { interval_seconds } => format!("interval:{interval_seconds}"),
        Schedule::Daily { time } => format!("daily:{time}"),
    }
}

pub(crate) fn next_run_after(schedule: &Schedule, now: DateTime<Local>) -> Option<DateTime<Local>> {
    match schedule {
        Schedule::Manual => None,
        Schedule::Interval { interval_seconds } => {
            let seconds = (*interval_seconds).max(60) as i64;
            Some(now + ChronoDuration::seconds(seconds))
        }
        Schedule::Daily { time } => {
            let time = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
            let today = now.date_naive();
            let today_at = local_datetime(today, time)?;
            if today_at >= now {
                return Some(today_at);
            }
            local_datetime(today.succ_opt()?, time)
        }
    }
}

fn local_datetime(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
    match Local.from_local_datetime(&date.and_time(time)) {
        LocalResult::Single(value) => Some(value),
        LocalResult::Ambiguous(first, _) => Some(first),
        // Spring-forward gap: use the first valid instant after the gap.
        LocalResult::None => Local
            .from_local_datetime(&(date.and_time(time) + ChronoDuration::hours(1)))
            .earliest(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::job::Schedule;

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 10, 30, hour, minute, 0)
            .single()
            .expect("valid local time")
    }

    #[test]
    fn interval_schedules_from_now() {
        let now = at(9, 0);
        let next = next_run_after(
            &Schedule::Interval {
                interval_seconds: 3600,
            },
            now,
        )
        .unwrap();
        assert_eq!(next, at(10, 0));
    }

    #[test]
    fn daily_uses_today_when_still_ahead() {
        let next = next_run_after(
            &Schedule::Daily {
                time: "10:00".to_string(),
            },
            at(9, 0),
        )
        .unwrap();
        assert_eq!(next, at(10, 0));
    }

    #[test]
    fn daily_rolls_to_tomorrow_when_passed() {
        let next = next_run_after(
            &Schedule::Daily {
                time: "08:00".to_string(),
            },
            at(9, 0),
        )
        .unwrap();
        assert_eq!(next, at(8, 0) + ChronoDuration::days(1));
    }

    #[test]
    fn manual_and_invalid_daily_have_no_next_run() {
        assert!(next_run_after(&Schedule::Manual, at(9, 0)).is_none());
        assert!(next_run_after(
            &Schedule::Daily {
                time: "not-a-time".to_string()
            },
            at(9, 0)
        )
        .is_none());
    }
}
