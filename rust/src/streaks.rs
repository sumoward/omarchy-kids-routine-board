use crate::models::{ChildProfile, Routine, RoutineStep, date_key, parse_date_key};
use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineProgress {
    pub routine_id: String,
    pub completed_count: usize,
    pub total_count: usize,
    pub stars_earned: u32,
    pub stars_possible: u32,
    pub bonus_awarded: bool,
    pub is_complete: bool,
    pub next_step: Option<RoutineStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StreakSummary {
    pub current_streak: u32,
    pub best_streak: u32,
    pub completed_today: bool,
    pub total_completed_days: u32,
}

pub fn routine_progress(child: &ChildProfile, routine: &Routine, date: NaiveDate) -> RoutineProgress {
    let key = date_key(date);
    let log = child.day_logs.get(&key);
    let done_ids = log
        .and_then(|l| l.completed_steps.get(&routine.id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut completed_count = 0usize;
    let mut stars_earned = 0u32;
    let mut stars_possible = routine.completion_bonus_stars;
    let mut next_step: Option<RoutineStep> = None;

    for step in &routine.steps {
        stars_possible = stars_possible.saturating_add(step.stars);
        if done_ids.iter().any(|id| id == &step.id) {
            completed_count += 1;
            stars_earned = stars_earned.saturating_add(step.stars);
        } else if next_step.is_none() {
            next_step = Some(step.clone());
        }
    }

    let bonus_awarded = log
        .map(|l| l.bonus_awarded_routines.iter().any(|id| id == &routine.id))
        .unwrap_or(false);
    if bonus_awarded {
        stars_earned = stars_earned.saturating_add(routine.completion_bonus_stars);
    }

    let total_count = routine.steps.len();
    let is_complete = total_count > 0 && completed_count == total_count;

    RoutineProgress {
        routine_id: routine.id.clone(),
        completed_count,
        total_count,
        stars_earned,
        stars_possible,
        bonus_awarded,
        is_complete,
        next_step,
    }
}

/// Returns true if at least one non-empty routine was fully completed on `date`.
pub fn is_day_completed(child: &ChildProfile, date: NaiveDate) -> bool {
    let key = date_key(date);
    let Some(log) = child.day_logs.get(&key) else {
        return false;
    };
    for routine in &child.routines {
        if routine.steps.is_empty() {
            continue;
        }
        if let Some(done) = log.completed_steps.get(&routine.id)
            && routine.steps.iter().all(|s| done.iter().any(|id| id == &s.id))
        {
            return true;
        }
    }
    false
}

pub fn child_streaks(child: &ChildProfile, today: NaiveDate) -> StreakSummary {
    let mut completed_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    for key in child.day_logs.keys() {
        if let Some(d) = parse_date_key(key)
            && d <= today
            && is_day_completed(child, d)
        {
            completed_dates.insert(d);
        }
    }

    let completed_today = completed_dates.contains(&today);
    let total_completed_days = completed_dates.len() as u32;

    // Best streak across all recorded completed dates.
    let mut best_streak = 0u32;
    let mut run = 0u32;
    let mut prev: Option<NaiveDate> = None;
    for &d in &completed_dates {
        if prev.is_some_and(|p| p + Duration::days(1) == d) {
            run += 1;
        } else {
            run = 1;
        }
        if run > best_streak {
            best_streak = run;
        }
        prev = Some(d);
    }

    // Current streak: count backwards from today if completed today,
    // otherwise from yesterday so a streak stays alive until end-of-day.
    let mut current_streak = 0u32;
    let mut cursor = if completed_today {
        today
    } else {
        today - Duration::days(1)
    };
    while completed_dates.contains(&cursor) {
        current_streak += 1;
        cursor -= Duration::days(1);
    }

    StreakSummary {
        current_streak,
        best_streak,
        completed_today,
        total_completed_days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ChildProfile;

    fn complete_routine_on(child: &mut ChildProfile, routine_id: &str, date: NaiveDate) {
        let step_ids: Vec<String> = child
            .routines
            .iter()
            .find(|r| r.id == routine_id)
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
            .insert(routine_id.to_string(), step_ids);
    }

    #[test]
    fn streak_counts_consecutive_days_and_preserves_grace_period() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();

        complete_routine_on(&mut child, "morning", d1);
        complete_routine_on(&mut child, "bedtime", d2);
        complete_routine_on(&mut child, "morning", d3);

        // Today not finished yet -> current streak stays 3!
        let s = child_streaks(&child, today);
        assert_eq!(s.current_streak, 3);
        assert_eq!(s.best_streak, 3);
        assert!(!s.completed_today);

        // Completing today increments streak to 4.
        complete_routine_on(&mut child, "morning", today);
        let s2 = child_streaks(&child, today);
        assert_eq!(s2.current_streak, 4);
        assert_eq!(s2.best_streak, 4);
        assert!(s2.completed_today);
    }

    #[test]
    fn streak_breaks_after_missed_day_while_keeping_best() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        for day in [1, 2, 3, 4, 7, 8] {
            let d = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
            complete_routine_on(&mut child, "bedtime", d);
        }

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let s = child_streaks(&child, today);
        assert_eq!(s.current_streak, 2);
        assert_eq!(s.best_streak, 4);
        assert_eq!(s.total_completed_days, 6);
    }
}
