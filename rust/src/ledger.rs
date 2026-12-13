use crate::models::{
    ChildProfile, LedgerEntry, LedgerKind, MAX_NOTE_LEN, date_key, new_id, sanitize_text,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LedgerError {
    #[error("Routine '{0}' not found")]
    RoutineNotFound(String),
    #[error("Step '{0}' not found in routine '{1}'")]
    StepNotFound(String, String),
    #[error("Reward '{0}' not found")]
    RewardNotFound(String),
    #[error("Reward '{0}' is currently disabled")]
    RewardDisabled(String),
    #[error("Not enough stars: have {have}, need {need}")]
    InsufficientStars { have: i64, need: i64 },
    #[error("Adjustment cannot be zero")]
    ZeroAdjustment,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StepToggleOutcome {
    pub completed: bool,
    pub routine_completed_now: bool,
    pub bonus_awarded_now: bool,
    pub stars_delta: i64,
    pub balance_after: i64,
}

pub fn star_balance(child: &ChildProfile) -> i64 {
    child.ledger.iter().map(|e| e.delta).sum::<i64>().max(0)
}

pub fn set_step_completed(
    child: &mut ChildProfile,
    routine_id: &str,
    step_id: &str,
    date: NaiveDate,
    desired_completed: bool,
    now: DateTime<Utc>,
) -> Result<StepToggleOutcome, LedgerError> {
    let routine = child
        .routines
        .iter()
        .find(|r| r.id == routine_id)
        .ok_or_else(|| LedgerError::RoutineNotFound(routine_id.to_string()))?;

    if !routine.steps.iter().any(|s| s.id == step_id) {
        return Err(LedgerError::StepNotFound(
            step_id.to_string(),
            routine_id.to_string(),
        ));
    }

    let key = date_key(date);
    let already_done = child
        .day_logs
        .get(&key)
        .and_then(|l| l.completed_steps.get(routine_id))
        .is_some_and(|list| list.iter().any(|id| id == step_id));

    if already_done == desired_completed {
        return Ok(StepToggleOutcome {
            completed: already_done,
            routine_completed_now: false,
            bonus_awarded_now: false,
            stars_delta: 0,
            balance_after: star_balance(child),
        });
    }

    toggle_step(child, routine_id, step_id, date, now)
}

pub fn toggle_step(
    child: &mut ChildProfile,
    routine_id: &str,
    step_id: &str,
    date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<StepToggleOutcome, LedgerError> {
    let routine = child
        .routines
        .iter()
        .find(|r| r.id == routine_id)
        .ok_or_else(|| LedgerError::RoutineNotFound(routine_id.to_string()))?
        .clone();

    let step = routine
        .steps
        .iter()
        .find(|s| s.id == step_id)
        .ok_or_else(|| LedgerError::StepNotFound(step_id.to_string(), routine_id.to_string()))?
        .clone();

    let key = date_key(date);
    let current_balance = star_balance(child);
    let already_done = child
        .day_logs
        .get(&key)
        .and_then(|l| l.completed_steps.get(routine_id))
        .is_some_and(|list| list.iter().any(|id| id == step_id));

    let mut total_delta: i64 = 0;
    let mut new_balance = current_balance;
    let mut routine_completed_now = false;
    let mut bonus_awarded_now = false;

    if already_done {
        // Undo step completion
        if let Some(log) = child.day_logs.get_mut(&key)
            && let Some(list) = log.completed_steps.get_mut(routine_id)
        {
            list.retain(|id| id != step_id);
        }
        let deduct = (step.stars as i64).min(new_balance);
        if deduct > 0 {
            new_balance -= deduct;
            total_delta -= deduct;
            child.ledger.push(LedgerEntry {
                id: new_id(),
                timestamp: now,
                kind: LedgerKind::StepUndone,
                delta: -deduct,
                balance_after: new_balance,
                note: format!("Undid: {}", step.label),
                routine_id: Some(routine.id.clone()),
                step_id: Some(step.id.clone()),
                reward_id: None,
            });
        }
    } else {
        // Mark step completed
        let log = child.day_logs.entry(key.clone()).or_default();
        let list = log
            .completed_steps
            .entry(routine_id.to_string())
            .or_default();
        if !list.iter().any(|id| id == step_id) {
            list.push(step_id.to_string());
        }

        let earned = step.stars as i64;
        if earned > 0 {
            new_balance += earned;
            total_delta += earned;
            child.ledger.push(LedgerEntry {
                id: new_id(),
                timestamp: now,
                kind: LedgerKind::StepCompleted,
                delta: earned,
                balance_after: new_balance,
                note: format!("{}: {}", routine.name, step.label),
                routine_id: Some(routine.id.clone()),
                step_id: Some(step.id.clone()),
                reward_id: None,
            });
        }

        // Check if routine is now fully complete and bonus hasn't been awarded yet today.
        let all_done = !routine.steps.is_empty()
            && child
                .day_logs
                .get(&key)
                .and_then(|l| l.completed_steps.get(routine_id))
                .is_some_and(|done| {
                    routine
                        .steps
                        .iter()
                        .all(|s| done.iter().any(|id| id == &s.id))
                });

        if all_done {
            routine_completed_now = true;
            let bonus_already = child
                .day_logs
                .get(&key)
                .is_some_and(|l| l.bonus_awarded_routines.iter().any(|id| id == routine_id));
            if !bonus_already && routine.completion_bonus_stars > 0 {
                child
                    .day_logs
                    .entry(key)
                    .or_default()
                    .bonus_awarded_routines
                    .push(routine_id.to_string());
                let bonus = routine.completion_bonus_stars as i64;
                new_balance += bonus;
                total_delta += bonus;
                bonus_awarded_now = true;
                child.ledger.push(LedgerEntry {
                    id: new_id(),
                    timestamp: now,
                    kind: LedgerKind::RoutineBonus,
                    delta: bonus,
                    balance_after: new_balance,
                    note: format!("Completed {} routine!", routine.name),
                    routine_id: Some(routine.id.clone()),
                    step_id: None,
                    reward_id: None,
                });
            }
        }
    }

    Ok(StepToggleOutcome {
        completed: !already_done,
        routine_completed_now,
        bonus_awarded_now,
        stars_delta: total_delta,
        balance_after: new_balance,
    })
}

pub fn parent_adjust_stars(
    child: &mut ChildProfile,
    delta: i64,
    note: &str,
    now: DateTime<Utc>,
) -> Result<LedgerEntry, LedgerError> {
    if delta == 0 {
        return Err(LedgerError::ZeroAdjustment);
    }
    let current = star_balance(child);
    let next = current + delta;
    if next < 0 {
        return Err(LedgerError::InsufficientStars {
            have: current,
            need: -delta,
        });
    }
    let clean_note = sanitize_text(note, MAX_NOTE_LEN);
    let entry = LedgerEntry {
        id: new_id(),
        timestamp: now,
        kind: LedgerKind::ParentAdjustment,
        delta,
        balance_after: next,
        note: if clean_note.is_empty() {
            if delta > 0 {
                "Parent bonus stars".to_string()
            } else {
                "Parent star adjustment".to_string()
            }
        } else {
            clean_note
        },
        routine_id: None,
        step_id: None,
        reward_id: None,
    };
    child.ledger.push(entry.clone());
    Ok(entry)
}

pub fn redeem_reward(
    child: &mut ChildProfile,
    reward_id: &str,
    now: DateTime<Utc>,
) -> Result<LedgerEntry, LedgerError> {
    let reward = child
        .rewards
        .iter()
        .find(|r| r.id == reward_id)
        .ok_or_else(|| LedgerError::RewardNotFound(reward_id.to_string()))?
        .clone();

    if !reward.enabled {
        return Err(LedgerError::RewardDisabled(reward.title));
    }

    let current = star_balance(child);
    let cost = reward.cost_stars as i64;
    if current < cost {
        return Err(LedgerError::InsufficientStars {
            have: current,
            need: cost,
        });
    }

    let next = current - cost;
    let entry = LedgerEntry {
        id: new_id(),
        timestamp: now,
        kind: LedgerKind::RewardRedeemed,
        delta: -cost,
        balance_after: next,
        note: format!("Redeemed: {}", reward.title),
        routine_id: None,
        step_id: None,
        reward_id: Some(reward.id),
    };
    child.ledger.push(entry.clone());
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ChildProfile;

    #[test]
    fn completing_all_steps_awards_step_stars_and_single_bonus() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let date = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let now = Utc::now();

        let step_ids: Vec<String> = child
            .routines
            .iter()
            .find(|r| r.id == "bedtime")
            .unwrap()
            .steps
            .iter()
            .map(|s| s.id.clone())
            .collect();

        // Bedtime has 4 steps (1 star each) + 2 bonus stars = 6 total.
        for (idx, sid) in step_ids.iter().enumerate() {
            let out = toggle_step(&mut child, "bedtime", sid, date, now).unwrap();
            assert!(out.completed);
            if idx + 1 == step_ids.len() {
                assert!(out.routine_completed_now);
                assert!(out.bonus_awarded_now);
            } else {
                assert!(!out.bonus_awarded_now);
            }
        }
        assert_eq!(star_balance(&child), 6);

        // Undoing and re-completing the last step does NOT double-award the bonus.
        let last = step_ids.last().unwrap();
        let undo = toggle_step(&mut child, "bedtime", last, date, now).unwrap();
        assert!(!undo.completed);
        assert_eq!(star_balance(&child), 5);

        let redo = toggle_step(&mut child, "bedtime", last, date, now).unwrap();
        assert!(redo.completed);
        assert!(redo.routine_completed_now);
        assert!(!redo.bonus_awarded_now);
        assert_eq!(star_balance(&child), 6);
    }

    #[test]
    fn redeem_reward_enforces_balance_and_updates_ledger() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let now = Utc::now();

        // Extra bedtime story costs 5 stars; currently have 0.
        assert_eq!(
            redeem_reward(&mut child, "extra-story", now),
            Err(LedgerError::InsufficientStars { have: 0, need: 5 })
        );

        parent_adjust_stars(&mut child, 7, "Great helper", now).unwrap();
        assert_eq!(star_balance(&child), 7);

        let redeemed = redeem_reward(&mut child, "extra-story", now).unwrap();
        assert_eq!(redeemed.delta, -5);
        assert_eq!(redeemed.balance_after, 2);
        assert_eq!(star_balance(&child), 2);
    }

    #[test]
    fn parent_adjustment_prevents_negative_balance_and_zero() {
        let mut child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let now = Utc::now();

        assert_eq!(
            parent_adjust_stars(&mut child, 0, "noop", now),
            Err(LedgerError::ZeroAdjustment)
        );
        assert_eq!(
            parent_adjust_stars(&mut child, -3, "deduct", now),
            Err(LedgerError::InsufficientStars { have: 0, need: 3 })
        );
    }
}
