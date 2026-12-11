use crate::models::{ChildProfile, Routine, ScheduleWindow};
use crate::streaks::routine_progress;
use chrono::{Datelike, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRoutineResolution {
    pub active_routine_id: Option<String>,
    pub in_schedule_window: bool,
    pub reminder_due: bool,
    pub next_routine_id: Option<String>,
    pub minutes_until_next: Option<u32>,
}

pub fn minute_of_day(dt: NaiveDateTime) -> u16 {
    (dt.hour() * 60 + dt.minute()) as u16
}

pub fn is_window_active(window: &ScheduleWindow, dt: NaiveDateTime) -> bool {
    if !window.days.matches(dt.weekday()) {
        return false;
    }
    let now_min = minute_of_day(dt);
    if window.start_minute <= window.end_minute {
        now_min >= window.start_minute && now_min < window.end_minute
    } else {
        // Overnight window (e.g., 21:00 to 06:00)
        now_min >= window.start_minute || now_min < window.end_minute
    }
}

pub fn resolve_active_routine(child: &ChildProfile, now: NaiveDateTime) -> ActiveRoutineResolution {
    let today = now.date();
    let active_matches: Vec<&Routine> = child
        .routines
        .iter()
        .filter(|r| is_window_active(&r.schedule, now))
        .collect();

    if !active_matches.is_empty() {
        // Prefer the first active routine that still has unfinished steps.
        let chosen = active_matches
            .iter()
            .copied()
            .find(|r| !routine_progress(child, r, today).is_complete)
            .unwrap_or(active_matches[0]);

        let progress = routine_progress(child, chosen, today);
        let reminder_due = chosen.schedule.reminder_enabled && !progress.is_complete;

        return ActiveRoutineResolution {
            active_routine_id: Some(chosen.id.clone()),
            in_schedule_window: true,
            reminder_due,
            next_routine_id: None,
            minutes_until_next: None,
        };
    }

    // No routine is currently inside its window. Find the next upcoming routine today.
    let now_min = minute_of_day(now);
    let mut best_next: Option<(&Routine, u32)> = None;
    for routine in &child.routines {
        if routine.schedule.days.matches(now.weekday()) && routine.schedule.start_minute > now_min {
            let delta = (routine.schedule.start_minute - now_min) as u32;
            if best_next.is_none_or(|(_, d)| delta < d) {
                best_next = Some((routine, delta));
            }
        }
    }

    // Fallback active routine: next upcoming today, or first matching today, or first overall.
    let fallback_id = best_next
        .map(|(r, _)| r.id.clone())
        .or_else(|| {
            child
                .routines
                .iter()
                .find(|r| r.schedule.days.matches(now.weekday()))
                .map(|r| r.id.clone())
        })
        .or_else(|| child.routines.first().map(|r| r.id.clone()));

    ActiveRoutineResolution {
        active_routine_id: fallback_id,
        in_schedule_window: false,
        reminder_due: false,
        next_routine_id: best_next.map(|(r, _)| r.id.clone()),
        minutes_until_next: best_next.map(|(_, d)| d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ChildProfile, date_key};
    use chrono::NaiveDate;

    fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn weekday_morning_activates_morning_routine_with_reminder() {
        let child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        // 2026-12-07 is Monday, 07:15
        let res = resolve_active_routine(&child, dt(2026, 12, 7, 7, 15));
        assert_eq!(res.active_routine_id.as_deref(), Some("morning"));
        assert!(res.in_schedule_window);
        assert!(res.reminder_due);
    }

    #[test]
    fn reminder_clears_when_active_routine_is_complete() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let date = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let step_ids: Vec<String> = child
            .routines
            .iter()
            .find(|r| r.id == "morning")
            .unwrap()
            .steps
            .iter()
            .map(|s| s.id.clone())
            .collect();
        child
            .day_logs
            .entry(date_key(date))
            .or_default()
            .completed_steps
            .insert("morning".to_string(), step_ids);

        let res = resolve_active_routine(&child, dt(2026, 12, 7, 7, 45));
        assert_eq!(res.active_routine_id.as_deref(), Some("morning"));
        assert!(res.in_schedule_window);
        assert!(!res.reminder_due);
    }

    #[test]
    fn saturday_morning_activates_weekend_routine() {
        let child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        // 2026-12-12 is Saturday, 09:30
        let res = resolve_active_routine(&child, dt(2026, 12, 12, 9, 30));
        assert_eq!(res.active_routine_id.as_deref(), Some("weekend"));
        assert!(res.in_schedule_window);
        assert!(res.reminder_due);
    }

    #[test]
    fn between_windows_surfaces_next_upcoming_routine() {
        let child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        // Monday 13:00 -> After School starts at 15:00 (120 mins away)
        let res = resolve_active_routine(&child, dt(2026, 12, 7, 13, 0));
        assert!(!res.in_schedule_window);
        assert!(!res.reminder_due);
        assert_eq!(res.next_routine_id.as_deref(), Some("after-school"));
        assert_eq!(res.minutes_until_next, Some(120));
        assert_eq!(res.active_routine_id.as_deref(), Some("after-school"));
    }
}
