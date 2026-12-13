use crate::ledger::{
    LedgerError, StepToggleOutcome, parent_adjust_stars, redeem_reward, set_step_completed,
    star_balance, toggle_step,
};
use crate::models::{
    AppState, ChildProfile, LedgerEntry, MAX_ICON_LEN, MAX_LABEL_LEN, RewardItem, Routine,
    RoutineStep, ScheduleWindow, date_key, new_id, parse_date_key, sanitize_text,
};
use crate::pin::{PinError, hash_pin, verify_pin};
use crate::schedule::{ActiveRoutineResolution, resolve_active_routine};
use crate::storage::{
    StorageError, acquire_state_lock, load_existing, load_or_init_locked, save_atomic,
};
use crate::streaks::{RoutineProgress, StreakSummary, child_streaks, routine_progress};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

pub const PROTOCOL_VERSION: u32 = 1;
pub const PARENT_UNLOCK_TTL_SECONDS: i64 = 300;
const RECENT_LEDGER_LIMIT: usize = 30;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestEnvelope {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(flatten)]
    pub command: Command,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Command {
    Ping,
    BarSummary,
    GetSnapshot,
    SelectChild {
        #[serde(rename = "childId")]
        child_id: String,
    },
    ToggleStep {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        #[serde(rename = "routineId")]
        routine_id: String,
        #[serde(rename = "stepId")]
        step_id: String,
        #[serde(default)]
        date: Option<String>,
        #[serde(default)]
        completed: Option<bool>,
    },
    SetPin {
        pin: String,
        #[serde(default, rename = "currentPin")]
        current_pin: Option<String>,
    },
    UnlockParent {
        pin: String,
    },
    LockParent,
    AddChild {
        name: String,
        #[serde(default)]
        avatar: Option<String>,
        #[serde(default, rename = "accentColor")]
        accent_color: Option<String>,
        #[serde(default)]
        pin: Option<String>,
    },
    RemoveChild {
        #[serde(rename = "childId")]
        child_id: String,
        #[serde(default)]
        pin: Option<String>,
    },
    UpsertRoutine {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        routine: RoutineInput,
        #[serde(default)]
        pin: Option<String>,
    },
    DeleteRoutine {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        #[serde(rename = "routineId")]
        routine_id: String,
        #[serde(default)]
        pin: Option<String>,
    },
    AdjustStars {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        delta: i64,
        #[serde(default)]
        note: String,
        #[serde(default)]
        pin: Option<String>,
    },
    UpsertReward {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        reward: RewardInput,
        #[serde(default)]
        pin: Option<String>,
    },
    DeleteReward {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        #[serde(rename = "rewardId")]
        reward_id: String,
        #[serde(default)]
        pin: Option<String>,
    },
    RedeemReward {
        #[serde(default, rename = "childId")]
        child_id: Option<String>,
        #[serde(rename = "rewardId")]
        reward_id: String,
        #[serde(default)]
        pin: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub schedule: ScheduleWindow,
    #[serde(default)]
    pub completion_bonus_stars: u32,
    pub steps: Vec<StepInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepInput {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<u32>,
    #[serde(default = "default_stars")]
    pub stars: u32,
}

fn default_stars() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardInput {
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub cost_stars: u32,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseEnvelope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub ok: bool,
    pub protocol_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorPayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarSummary {
    pub protocol_version: u32,
    pub child_id: String,
    pub child_name: String,
    pub child_avatar: String,
    pub routine_id: Option<String>,
    pub routine_name: Option<String>,
    pub routine_icon: Option<String>,
    pub completed_count: usize,
    pub total_count: usize,
    pub star_balance: i64,
    pub current_streak: u32,
    pub in_schedule_window: bool,
    pub reminder_due: bool,
    pub next_step: Option<RoutineStep>,
    pub next_routine_name: Option<String>,
    pub minutes_until_next: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildSummaryView {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub accent_color: String,
    pub star_balance: i64,
    pub streaks: StreakSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineView {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub schedule: ScheduleWindow,
    pub completion_bonus_stars: u32,
    pub steps: Vec<RoutineStep>,
    pub completed_step_ids: Vec<String>,
    pub progress: RoutineProgress,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildDetailView {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub accent_color: String,
    pub star_balance: i64,
    pub streaks: StreakSummary,
    pub schedule: ActiveRoutineResolution,
    pub routines: Vec<RoutineView>,
    pub rewards: Vec<RewardItem>,
    pub recent_ledger: Vec<LedgerEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotView {
    pub protocol_version: u32,
    pub today: String,
    pub pin_configured: bool,
    pub parent_unlocked: bool,
    pub active_child_id: Option<String>,
    pub children: Vec<ChildSummaryView>,
    pub active_child: Option<ChildDetailView>,
    pub bar_summary: Option<BarSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToggleStepResponse {
    pub outcome: StepToggleOutcome,
    pub snapshot: SnapshotView,
}

pub struct Session {
    state_path: PathBuf,
    state: AppState,
    parent_unlocked_until: Option<DateTime<Utc>>,
    volatile_pin_state: Option<(u32, Option<DateTime<Utc>>)>,
}

impl Session {
    pub fn open(state_path: PathBuf) -> Result<Self, StorageError> {
        let state = load_or_init_locked(&state_path)?;
        Ok(Self {
            state_path,
            state,
            parent_unlocked_until: None,
            volatile_pin_state: None,
        })
    }

    /// Open an existing state snapshot without acquiring a writable lock file,
    /// falling back to locked initialization only when the state file does not exist.
    pub fn open_read_only(state_path: PathBuf) -> Result<Self, StorageError> {
        if let Some(state) = load_existing(&state_path)? {
            return Ok(Self {
                state_path,
                state,
                parent_unlocked_until: None,
                volatile_pin_state: None,
            });
        }
        Self::open(state_path)
    }

    pub fn is_parent_unlocked(&self, now_utc: DateTime<Utc>) -> bool {
        self.parent_unlocked_until
            .is_some_and(|until| now_utc < until)
    }

    pub fn handle_line(&mut self, line: &str) -> ResponseEnvelope {
        self.handle_line_at(line, Local::now().naive_local(), Utc::now())
    }

    pub fn handle_line_at(
        &mut self,
        line: &str,
        now_local: NaiveDateTime,
        now_utc: DateTime<Utc>,
    ) -> ResponseEnvelope {
        let req: RequestEnvelope = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => {
                return ResponseEnvelope::err(None, "invalid_json", format!("Invalid request: {e}"));
            }
        };
        self.handle_request(req, now_local, now_utc)
    }

    pub fn handle_request(
        &mut self,
        req: RequestEnvelope,
        now_local: NaiveDateTime,
        now_utc: DateTime<Utc>,
    ) -> ResponseEnvelope {
        let id = req.id.clone();
        match self.dispatch(req.command, now_local, now_utc) {
            Ok(data) => ResponseEnvelope::ok(id, data),
            Err((code, message)) => ResponseEnvelope::err(id, code, message),
        }
    }

    pub fn build_bar_summary(&self, now_local: NaiveDateTime) -> Option<BarSummary> {
        let child = self.state.active_child()?;
        let today = now_local.date();
        let sched = resolve_active_routine(child, now_local);
        let active_routine = sched
            .active_routine_id
            .as_deref()
            .and_then(|rid| child.routines.iter().find(|r| r.id == rid));
        let progress = active_routine.map(|r| routine_progress(child, r, today));
        let next_routine_name = sched
            .next_routine_id
            .as_deref()
            .and_then(|rid| child.routines.iter().find(|r| r.id == rid))
            .map(|r| r.name.clone());

        Some(BarSummary {
            protocol_version: PROTOCOL_VERSION,
            child_id: child.id.clone(),
            child_name: child.name.clone(),
            child_avatar: child.avatar.clone(),
            routine_id: active_routine.map(|r| r.id.clone()),
            routine_name: active_routine.map(|r| r.name.clone()),
            routine_icon: active_routine.map(|r| r.icon.clone()),
            completed_count: progress.as_ref().map_or(0, |p| p.completed_count),
            total_count: progress.as_ref().map_or(0, |p| p.total_count),
            star_balance: star_balance(child),
            current_streak: child_streaks(child, today).current_streak,
            in_schedule_window: sched.in_schedule_window,
            reminder_due: sched.reminder_due,
            next_step: progress.and_then(|p| p.next_step),
            next_routine_name,
            minutes_until_next: sched.minutes_until_next,
        })
    }

    pub fn build_snapshot(
        &self,
        now_local: NaiveDateTime,
        now_utc: DateTime<Utc>,
    ) -> SnapshotView {
        let today = now_local.date();
        let today_str = date_key(today);
        let children: Vec<ChildSummaryView> = self
            .state
            .children
            .iter()
            .map(|c| ChildSummaryView {
                id: c.id.clone(),
                name: c.name.clone(),
                avatar: c.avatar.clone(),
                accent_color: c.accent_color.clone(),
                star_balance: star_balance(c),
                streaks: child_streaks(c, today),
            })
            .collect();

        let active_child = self.state.active_child().map(|c| {
            let sched = resolve_active_routine(c, now_local);
            let day_log = c.day_logs.get(&today_str);
            let routines = c
                .routines
                .iter()
                .map(|r| {
                    let completed_step_ids = day_log
                        .and_then(|l| l.completed_steps.get(&r.id))
                        .cloned()
                        .unwrap_or_default();
                    let progress = routine_progress(c, r, today);
                    RoutineView {
                        id: r.id.clone(),
                        name: r.name.clone(),
                        icon: r.icon.clone(),
                        schedule: r.schedule.clone(),
                        completion_bonus_stars: r.completion_bonus_stars,
                        steps: r.steps.clone(),
                        completed_step_ids,
                        progress,
                    }
                })
                .collect();

            let recent_ledger: Vec<LedgerEntry> = c
                .ledger
                .iter()
                .rev()
                .take(RECENT_LEDGER_LIMIT)
                .cloned()
                .collect();

            ChildDetailView {
                id: c.id.clone(),
                name: c.name.clone(),
                avatar: c.avatar.clone(),
                accent_color: c.accent_color.clone(),
                star_balance: star_balance(c),
                streaks: child_streaks(c, today),
                schedule: sched,
                routines,
                rewards: c.rewards.clone(),
                recent_ledger,
            }
        });

        SnapshotView {
            protocol_version: PROTOCOL_VERSION,
            today: today_str,
            pin_configured: self.state.parent_pin.is_some(),
            parent_unlocked: self.is_parent_unlocked(now_utc),
            active_child_id: self.state.active_child().map(|c| c.id.clone()),
            children,
            active_child,
            bar_summary: self.build_bar_summary(now_local),
        }
    }

    fn persist_state(&self, state: &AppState) -> Result<(), (String, String)> {
        save_atomic(&self.state_path, state)
            .map_err(|e| ("storage_error".to_string(), e.to_string()))
    }

    fn refresh_state(&mut self) {
        if let Ok(_lock) = acquire_state_lock(&self.state_path)
            && let Ok(Some(latest)) = load_existing(&self.state_path)
        {
            self.state = latest;
        }
    }

    fn mutate_and_persist<T, F>(&mut self, f: F) -> Result<T, (String, String)>
    where
        F: FnOnce(&mut AppState) -> Result<T, (String, String)>,
    {
        let _lock = acquire_state_lock(&self.state_path)
            .map_err(|e| ("storage_error".to_string(), e.to_string()))?;
        let mut staged = match load_existing(&self.state_path) {
            Ok(Some(latest)) => latest,
            Ok(None) => self.state.clone(),
            Err(e) => return Err(("storage_error".to_string(), e.to_string())),
        };
        let output = f(&mut staged)?;
        self.persist_state(&staged)?;
        self.state = staged;
        Ok(output)
    }

    fn require_parent_auth(
        &mut self,
        provided_pin: Option<&str>,
        now_utc: DateTime<Utc>,
    ) -> Result<(), (String, String)> {
        if let Some(pin) = provided_pin {
            let _lock = acquire_state_lock(&self.state_path)
                .map_err(|e| ("storage_error".to_string(), e.to_string()))?;
            let baseline = match load_existing(&self.state_path)
                .map_err(|e| ("storage_error".to_string(), e.to_string()))?
            {
                Some(latest) => {
                    self.state = latest.clone();
                    latest
                }
                None => self.state.clone(),
            };

            if baseline.parent_pin.is_none() {
                return Err((
                    "pin_not_configured".to_string(),
                    "Set a parent PIN before modifying routines or rewards".to_string(),
                ));
            }

            let mut staged = baseline.clone();
            if let (Some(rec), Some((failed_attempts, lockout_until))) =
                (staged.parent_pin.as_mut(), self.volatile_pin_state)
            {
                rec.failed_attempts = failed_attempts;
                rec.lockout_until = lockout_until;
            }
            let res = verify_pin(&mut staged.parent_pin, pin, now_utc);
            // Persist lockout / attempt counter updates under lock on freshly reloaded state,
            // publishing to live state only when persistence succeeds.
            if staged != baseline {
                if self.persist_state(&staged).is_ok() {
                    self.state = staged;
                    self.volatile_pin_state = None;
                } else if let Some(rec) = staged.parent_pin.as_ref() {
                    self.volatile_pin_state = Some((rec.failed_attempts, rec.lockout_until));
                }
            } else {
                self.volatile_pin_state = None;
            }
            res.map_err(map_pin_err)?;
            self.parent_unlocked_until = Some(now_utc + Duration::seconds(PARENT_UNLOCK_TTL_SECONDS));
            return Ok(());
        }

        if let Ok(_lock) = acquire_state_lock(&self.state_path)
            && let Ok(Some(latest)) = load_existing(&self.state_path)
        {
            self.state = latest;
        }

        if self.state.parent_pin.is_none() {
            return Err((
                "pin_not_configured".to_string(),
                "Set a parent PIN before modifying routines or rewards".to_string(),
            ));
        }

        if self.is_parent_unlocked(now_utc) {
            self.parent_unlocked_until = Some(now_utc + Duration::seconds(PARENT_UNLOCK_TTL_SECONDS));
            return Ok(());
        }

        Err((
            "pin_required".to_string(),
            "Parent PIN is required for this action".to_string(),
        ))
    }

    fn dispatch(
        &mut self,
        command: Command,
        now_local: NaiveDateTime,
        now_utc: DateTime<Utc>,
    ) -> Result<Value, (String, String)> {
        match command {
            Command::Ping => Ok(serde_json::json!({
                "protocolVersion": PROTOCOL_VERSION,
                "appVersion": env!("CARGO_PKG_VERSION"),
            })),

            Command::BarSummary => {
                self.refresh_state();
                let summary = self.build_bar_summary(now_local);
                to_json(summary)
            }

            Command::GetSnapshot => {
                self.refresh_state();
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::SelectChild { child_id } => {
                self.mutate_and_persist(|state| {
                    if state.find_child(&child_id).is_none() {
                        return Err((
                            "child_not_found".to_string(),
                            format!("Child '{child_id}' not found"),
                        ));
                    }
                    state.active_child_id = Some(child_id);
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::ToggleStep {
                child_id,
                routine_id,
                step_id,
                date,
                completed,
            } => {
                let target_date: NaiveDate = match date {
                    Some(ref d) => parse_date_key(d).ok_or_else(|| {
                        ("invalid_date".to_string(), format!("Invalid date '{d}', expected YYYY-MM-DD"))
                    })?,
                    None => now_local.date(),
                };
                let outcome = self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    match completed {
                        Some(desired) => set_step_completed(
                            child,
                            &routine_id,
                            &step_id,
                            target_date,
                            desired,
                            now_utc,
                        ),
                        None => toggle_step(child, &routine_id, &step_id, target_date, now_utc),
                    }
                    .map_err(map_ledger_err)
                })?;
                let snapshot = self.build_snapshot(now_local, now_utc);
                to_json(ToggleStepResponse { outcome, snapshot })
            }

            Command::SetPin { pin, current_pin } => {
                self.refresh_state();
                let had_pin = self.state.parent_pin.is_some();
                if had_pin {
                    self.require_parent_auth(current_pin.as_deref(), now_utc)?;
                }
                let record = hash_pin(&pin).map_err(map_pin_err)?;
                self.mutate_and_persist(|state| {
                    if !had_pin && state.parent_pin.is_some() {
                        return Err((
                            "pin_required".to_string(),
                            "Parent PIN is already configured".to_string(),
                        ));
                    }
                    state.parent_pin = Some(record);
                    Ok(())
                })?;
                self.volatile_pin_state = None;
                self.parent_unlocked_until =
                    Some(now_utc + Duration::seconds(PARENT_UNLOCK_TTL_SECONDS));
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::UnlockParent { pin } => {
                self.require_parent_auth(Some(&pin), now_utc)?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::LockParent => {
                self.parent_unlocked_until = None;
                self.refresh_state();
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::AddChild {
                name,
                avatar,
                accent_color,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                let clean_name = sanitize_text(&name, MAX_LABEL_LEN);
                if clean_name.is_empty() {
                    return Err((
                        "invalid_input".to_string(),
                        "Child name cannot be empty".to_string(),
                    ));
                }
                let clean_avatar = avatar
                    .as_deref()
                    .map(|a| sanitize_text(a, MAX_ICON_LEN))
                    .filter(|a| !a.is_empty())
                    .unwrap_or_else(|| "⭐".to_string());
                let clean_accent = accent_color
                    .as_deref()
                    .map(|c| sanitize_text(c, 16))
                    .filter(|c| !c.is_empty())
                    .unwrap_or_else(|| "#38bdf8".to_string());

                let child = ChildProfile::starter(&clean_name, &clean_avatar, &clean_accent);
                let new_child_id = child.id.clone();
                self.mutate_and_persist(|state| {
                    state.children.push(child);
                    state.active_child_id = Some(new_child_id);
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::RemoveChild { child_id, pin } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                self.mutate_and_persist(|state| {
                    if state.children.len() <= 1 {
                        return Err((
                            "cannot_remove_last_child".to_string(),
                            "At least one child profile must remain".to_string(),
                        ));
                    }
                    let before = state.children.len();
                    state.children.retain(|c| c.id != child_id);
                    if state.children.len() == before {
                        return Err((
                            "child_not_found".to_string(),
                            format!("Child '{child_id}' not found"),
                        ));
                    }
                    if state.active_child_id.as_deref() == Some(child_id.as_str()) {
                        state.active_child_id = state.children.first().map(|c| c.id.clone());
                    }
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::UpsertRoutine {
                child_id,
                routine,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                let validated = validate_routine_input(routine)?;
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    if let Some(existing) = child.routines.iter_mut().find(|r| r.id == validated.id)
                    {
                        *existing = validated;
                    } else {
                        child.routines.push(validated);
                    }
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::DeleteRoutine {
                child_id,
                routine_id,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    let before = child.routines.len();
                    child.routines.retain(|r| r.id != routine_id);
                    if child.routines.len() == before {
                        return Err((
                            "routine_not_found".to_string(),
                            format!("Routine '{routine_id}' not found"),
                        ));
                    }
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::AdjustStars {
                child_id,
                delta,
                note,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    parent_adjust_stars(child, delta, &note, now_utc).map_err(map_ledger_err)?;
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::UpsertReward {
                child_id,
                reward,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                let clean_title = sanitize_text(&reward.title, MAX_LABEL_LEN);
                if clean_title.is_empty() {
                    return Err((
                        "invalid_input".to_string(),
                        "Reward title cannot be empty".to_string(),
                    ));
                }
                if reward.cost_stars == 0 {
                    return Err((
                        "invalid_input".to_string(),
                        "Reward star cost must be at least 1".to_string(),
                    ));
                }
                let item = RewardItem {
                    id: reward.id.filter(|s| !s.trim().is_empty()).unwrap_or_else(new_id),
                    title: clean_title,
                    icon: reward
                        .icon
                        .as_deref()
                        .map(|i| sanitize_text(i, MAX_ICON_LEN))
                        .filter(|i| !i.is_empty())
                        .unwrap_or_else(|| "🎁".to_string()),
                    cost_stars: reward.cost_stars,
                    enabled: reward.enabled,
                };
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    if let Some(existing) = child.rewards.iter_mut().find(|r| r.id == item.id) {
                        *existing = item;
                    } else {
                        child.rewards.push(item);
                    }
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::DeleteReward {
                child_id,
                reward_id,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    let before = child.rewards.len();
                    child.rewards.retain(|r| r.id != reward_id);
                    if child.rewards.len() == before {
                        return Err((
                            "reward_not_found".to_string(),
                            format!("Reward '{reward_id}' not found"),
                        ));
                    }
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }

            Command::RedeemReward {
                child_id,
                reward_id,
                pin,
            } => {
                self.require_parent_auth(pin.as_deref(), now_utc)?;
                self.mutate_and_persist(|state| {
                    let child = target_child_mut(state, child_id.as_deref())?;
                    redeem_reward(child, &reward_id, now_utc).map_err(map_ledger_err)?;
                    Ok(())
                })?;
                to_json(self.build_snapshot(now_local, now_utc))
            }
        }
    }
}

fn target_child_mut<'a>(
    state: &'a mut AppState,
    child_id: Option<&str>,
) -> Result<&'a mut ChildProfile, (String, String)> {
    match child_id {
        Some(id) => state
            .find_child_mut(id)
            .ok_or_else(|| ("child_not_found".to_string(), format!("Child '{id}' not found"))),
        None => state
            .active_child_mut()
            .ok_or_else(|| ("no_children".to_string(), "No child profile configured".to_string())),
    }
}

fn validate_routine_input(input: RoutineInput) -> Result<Routine, (String, String)> {
    let name = sanitize_text(&input.name, MAX_LABEL_LEN);
    if name.is_empty() {
        return Err((
            "invalid_input".to_string(),
            "Routine name cannot be empty".to_string(),
        ));
    }
    if input.schedule.start_minute >= 1440 || input.schedule.end_minute >= 1440 {
        return Err((
            "invalid_input".to_string(),
            "Schedule minutes must be in range 0..1439".to_string(),
        ));
    }
    if input.steps.is_empty() {
        return Err((
            "invalid_input".to_string(),
            "Routine must have at least one step".to_string(),
        ));
    }
    let mut steps = Vec::with_capacity(input.steps.len());
    for s in input.steps {
        let label = sanitize_text(&s.label, MAX_LABEL_LEN);
        if label.is_empty() {
            return Err((
                "invalid_input".to_string(),
                "Step label cannot be empty".to_string(),
            ));
        }
        steps.push(RoutineStep {
            id: s.id.filter(|v| !v.trim().is_empty()).unwrap_or_else(new_id),
            label,
            icon: s
                .icon
                .as_deref()
                .map(|i| sanitize_text(i, MAX_ICON_LEN))
                .filter(|i| !i.is_empty())
                .unwrap_or_else(|| "⭐".to_string()),
            duration_secs: s.duration_secs.filter(|&d| d > 0),
            stars: s.stars,
        });
    }

    Ok(Routine {
        id: input
            .id
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(new_id),
        name,
        icon: input
            .icon
            .as_deref()
            .map(|i| sanitize_text(i, MAX_ICON_LEN))
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| "📋".to_string()),
        schedule: input.schedule,
        completion_bonus_stars: input.completion_bonus_stars,
        steps,
    })
}

fn to_json<T: Serialize>(value: T) -> Result<Value, (String, String)> {
    serde_json::to_value(value).map_err(|e| ("serialize_error".to_string(), e.to_string()))
}

fn map_pin_err(e: PinError) -> (String, String) {
    let code = match e {
        PinError::InvalidFormat => "invalid_pin_format",
        PinError::NotConfigured => "pin_not_configured",
        PinError::LockedOut(_) => "pin_locked_out",
        PinError::Incorrect => "pin_incorrect",
        PinError::HashFailure(_) => "pin_hash_error",
    };
    (code.to_string(), e.to_string())
}

fn map_ledger_err(e: LedgerError) -> (String, String) {
    let code = match e {
        LedgerError::RoutineNotFound(_) => "routine_not_found",
        LedgerError::StepNotFound(_, _) => "step_not_found",
        LedgerError::RewardNotFound(_) => "reward_not_found",
        LedgerError::RewardDisabled(_) => "reward_disabled",
        LedgerError::InsufficientStars { .. } => "insufficient_stars",
        LedgerError::ZeroAdjustment => "zero_adjustment",
    };
    (code.to_string(), e.to_string())
}

impl ResponseEnvelope {
    pub fn ok(id: Option<String>, data: Value) -> Self {
        Self {
            id,
            ok: true,
            protocol_version: PROTOCOL_VERSION,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(id: Option<String>, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            protocol_version: PROTOCOL_VERSION,
            data: None,
            error: Some(ErrorPayload {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::STATE_FILE_NAME;
    use tempfile::TempDir;

    fn sample_local() -> NaiveDateTime {
        // Monday 07:30
        NaiveDate::from_ymd_opt(2026, 12, 7)
            .unwrap()
            .and_hms_opt(7, 30, 0)
            .unwrap()
    }

    #[test]
    fn json_lines_protocol_end_to_end_flow() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut session = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        // 1. Ping
        let resp = session.handle_line_at(r#"{"id":"1","action":"ping"}"#, now_local, now_utc);
        assert!(resp.ok);
        assert_eq!(resp.id.as_deref(), Some("1"));

        // 2. Bar summary shows morning routine reminder
        let resp =
            session.handle_line_at(r#"{"id":"2","action":"bar_summary"}"#, now_local, now_utc);
        assert!(resp.ok);
        let data = resp.data.unwrap();
        assert_eq!(data["routineId"], "morning");
        assert_eq!(data["reminderDue"], true);
        assert_eq!(data["completedCount"], 0);
        assert_eq!(data["totalCount"], 5);

        // 3. Kid toggles a step without needing PIN
        let resp = session.handle_line_at(
            r#"{"id":"3","action":"toggle_step","routineId":"morning","stepId":"brush-teeth-am"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let data = resp.data.unwrap();
        assert_eq!(data["outcome"]["completed"], true);
        assert_eq!(data["outcome"]["balanceAfter"], 1);

        // 4. Parent action blocked before PIN is configured
        let resp = session.handle_line_at(
            r#"{"id":"4","action":"adjust_stars","delta":5,"note":"Bonus"}"#,
            now_local,
            now_utc,
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "pin_not_configured");

        // 5. Configure parent PIN over JSON stdin -> unlocks session
        let resp = session.handle_line_at(
            r#"{"id":"5","action":"set_pin","pin":"4321"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let snap = resp.data.unwrap();
        assert_eq!(snap["pinConfigured"], true);
        assert_eq!(snap["parentUnlocked"], true);
        // Ensure PIN hash is never leaked in snapshot JSON
        let snap_str = serde_json::to_string(&snap).unwrap();
        assert!(!snap_str.contains("argon2"));
        assert!(!snap_str.contains("4321"));

        // 6. Parent adjusts stars and redeems a reward
        let resp = session.handle_line_at(
            r#"{"id":"6","action":"adjust_stars","delta":10,"note":"Helped set table"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        assert_eq!(resp.data.unwrap()["activeChild"]["starBalance"], 11);

        let resp = session.handle_line_at(
            r#"{"id":"7","action":"redeem_reward","rewardId":"extra-story"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        assert_eq!(resp.data.unwrap()["activeChild"]["starBalance"], 6);

        // 7. Lock parent mode -> subsequent parent call requires PIN
        let resp = session.handle_line_at(r#"{"id":"8","action":"lock_parent"}"#, now_local, now_utc);
        assert!(resp.ok);
        assert_eq!(resp.data.unwrap()["parentUnlocked"], false);

        let resp = session.handle_line_at(
            r#"{"id":"9","action":"add_child","name":"Maya","avatar":"🦖"}"#,
            now_local,
            now_utc,
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "pin_required");

        // 8. Re-open session from disk and verify persistence + inline PIN auth
        let mut session2 = Session::open(path).unwrap();
        let resp = session2.handle_line_at(
            r#"{"id":"10","action":"add_child","name":"Maya","avatar":"🦖","pin":"4321"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let snap2 = resp.data.unwrap();
        assert_eq!(snap2["children"].as_array().unwrap().len(), 2);
        assert_eq!(snap2["activeChild"]["name"], "Maya");
    }

    #[test]
    fn invalid_json_returns_structured_error() {
        let tmp = TempDir::new().unwrap();
        let mut session = Session::open(tmp.path().join(STATE_FILE_NAME)).unwrap();
        let resp = session.handle_line_at("{bad", sample_local(), Utc::now());
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "invalid_json");
    }

    #[test]
    fn parent_can_upsert_and_delete_routines_and_rewards() {
        let tmp = TempDir::new().unwrap();
        let mut session = Session::open(tmp.path().join(STATE_FILE_NAME)).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        let resp = session.handle_line_at(
            r#"{"action":"set_pin","pin":"5678"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);

        let resp = session.handle_line_at(
            r#"{"action":"upsert_routine","routine":{"id":"music","name":"Piano Practice","icon":"🎹","schedule":{"days":{"kind":"weekdays"},"startMinute":1020,"endMinute":1080,"reminderEnabled":true},"completionBonusStars":2,"steps":[{"label":"Warm-up scales","icon":"🎵","durationSecs":180,"stars":1}]}}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let routines = resp.data.unwrap()["activeChild"]["routines"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(routines, 5);

        let resp = session.handle_line_at(
            r#"{"action":"delete_routine","routineId":"music"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let routines = resp.data.unwrap()["activeChild"]["routines"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(routines, 4);

        let resp = session.handle_line_at(
            r#"{"action":"upsert_reward","reward":{"id":"lego","title":"Build Lego set","icon":"🧱","costStars":12,"enabled":true}}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let rewards = resp.data.unwrap()["activeChild"]["rewards"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(rewards, 5);

        let resp = session.handle_line_at(
            r#"{"action":"delete_reward","rewardId":"lego"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let rewards = resp.data.unwrap()["activeChild"]["rewards"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(rewards, 4);
    }

    #[test]
    fn failed_persist_leaves_live_session_unchanged_and_retry_succeeds() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut session = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        // Replace state file with a directory so atomic rename fails deterministically.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();

        // Toggle step fails to persist -> live session must not retain step or star change.
        let resp = session.handle_line_at(
            r#"{"id":"1","action":"toggle_step","routineId":"morning","stepId":"brush-teeth-am"}"#,
            now_local,
            now_utc,
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "storage_error");

        let snap_resp =
            session.handle_line_at(r#"{"id":"2","action":"get_snapshot"}"#, now_local, now_utc);
        assert!(snap_resp.ok);
        let snap = snap_resp.data.unwrap();
        assert_eq!(snap["activeChild"]["starBalance"], 0);
        let morning = snap["activeChild"]["routines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "morning")
            .unwrap();
        assert!(morning["completedStepIds"].as_array().unwrap().is_empty());

        // SetPin failure must also leave PIN unconfigured and session locked.
        let resp = session.handle_line_at(
            r#"{"id":"3","action":"set_pin","pin":"4321"}"#,
            now_local,
            now_utc,
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "storage_error");

        let snap_resp =
            session.handle_line_at(r#"{"id":"4","action":"get_snapshot"}"#, now_local, now_utc);
        let snap = snap_resp.data.unwrap();
        assert_eq!(snap["pinConfigured"], false);
        assert_eq!(snap["parentUnlocked"], false);

        // Restore writable path and retry toggle_step -> applies cleanly (not reversed).
        std::fs::remove_dir(&path).unwrap();
        let resp = session.handle_line_at(
            r#"{"id":"5","action":"toggle_step","routineId":"morning","stepId":"brush-teeth-am"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let data = resp.data.unwrap();
        assert_eq!(data["outcome"]["completed"], true);
        assert_eq!(data["outcome"]["balanceAfter"], 1);
        assert_eq!(data["snapshot"]["activeChild"]["starBalance"], 1);
    }

    #[test]
    fn pin_lockout_still_enforced_when_storage_fails() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut session = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        let resp = session.handle_line_at(
            r#"{"action":"set_pin","pin":"4321"}"#,
            now_local,
            now_utc,
        );
        assert!(resp.ok);
        let resp = session.handle_line_at(r#"{"action":"lock_parent"}"#, now_local, now_utc);
        assert!(resp.ok);

        // Break atomic temp-file writes (read-only dir) while keeping lock + read working.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        }

        for _ in 0..crate::pin::MAX_FAILED_ATTEMPTS {
            let resp = session.handle_line_at(
                r#"{"action":"unlock_parent","pin":"0000"}"#,
                now_local,
                now_utc,
            );
            assert!(!resp.ok);
            assert_eq!(resp.error.unwrap().code, "pin_incorrect");
        }

        // Even with the right PIN, the session must enforce lockout.
        let resp = session.handle_line_at(
            r#"{"action":"unlock_parent","pin":"4321"}"#,
            now_local,
            now_utc + Duration::seconds(5),
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "pin_locked_out");

        // After cooldown expires, a wrong PIN must clear the expired lockout override
        // and count fresh failures instead of disabling rate limiting.
        let after_cooldown = now_utc + Duration::seconds(crate::pin::LOCKOUT_SECONDS + 1);
        for _ in 0..crate::pin::MAX_FAILED_ATTEMPTS {
            let resp = session.handle_line_at(
                r#"{"action":"unlock_parent","pin":"0000"}"#,
                now_local,
                after_cooldown,
            );
            assert!(!resp.ok);
            assert_eq!(resp.error.unwrap().code, "pin_incorrect");
        }
        let resp = session.handle_line_at(
            r#"{"action":"unlock_parent","pin":"4321"}"#,
            now_local,
            after_cooldown + Duration::seconds(5),
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "pin_locked_out");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn pin_auth_returns_storage_error_when_lock_or_reload_fails_and_never_overwrites_state() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut session = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        assert!(
            session
                .handle_line_at(r#"{"action":"set_pin","pin":"4321"}"#, now_local, now_utc)
                .ok
        );
        assert!(
            session
                .handle_line_at(r#"{"action":"lock_parent"}"#, now_local, now_utc)
                .ok
        );

        // Reload failure (corrupt JSON on disk) must return storage_error and leave disk untouched.
        std::fs::write(&path, "{not valid json").unwrap();
        let resp = session.handle_line_at(
            r#"{"action":"unlock_parent","pin":"0000"}"#,
            now_local,
            now_utc,
        );
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "storage_error");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not valid json");

        // Lock failure (symlink at lock path) must return storage_error and not overwrite newer state.
        let mut fresh = crate::models::AppState::default_starter();
        fresh.parent_pin = session.state.parent_pin.clone();
        fresh.children[0].name = "Updated Elsewhere".to_string();
        crate::storage::save_atomic(&path, &fresh).unwrap();

        #[cfg(unix)]
        {
            let lock_path = tmp.path().join(format!(".{STATE_FILE_NAME}.lock"));
            let _ = std::fs::remove_file(&lock_path);
            let dummy = tmp.path().join("dummy");
            std::fs::write(&dummy, "x").unwrap();
            std::os::unix::fs::symlink(&dummy, &lock_path).unwrap();

            let resp = session.handle_line_at(
                r#"{"action":"unlock_parent","pin":"0000"}"#,
                now_local,
                now_utc,
            );
            assert!(!resp.ok);
            assert_eq!(resp.error.unwrap().code, "storage_error");

            let on_disk = crate::storage::load_existing(&path).unwrap().unwrap();
            assert_eq!(on_disk.children[0].name, "Updated Elsewhere");
        }
    }

    #[test]
    fn successful_unlock_during_storage_failure_resets_attempt_counter() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut session = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        assert!(
            session
                .handle_line_at(r#"{"action":"set_pin","pin":"4321"}"#, now_local, now_utc)
                .ok
        );
        assert!(
            session
                .handle_line_at(r#"{"action":"lock_parent"}"#, now_local, now_utc)
                .ok
        );

        // Save 4 failed attempts while storage is writable.
        for _ in 0..(crate::pin::MAX_FAILED_ATTEMPTS - 1) {
            let resp = session.handle_line_at(
                r#"{"action":"unlock_parent","pin":"0000"}"#,
                now_local,
                now_utc,
            );
            assert_eq!(resp.error.unwrap().code, "pin_incorrect");
        }

        // Break atomic writes (read-only dir) while lock + reload still work,
        // unlock with the valid PIN, then lock again.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        assert!(
            session
                .handle_line_at(
                    r#"{"action":"unlock_parent","pin":"4321"}"#,
                    now_local,
                    now_utc,
                )
                .ok
        );
        assert!(
            session
                .handle_line_at(r#"{"action":"lock_parent"}"#, now_local, now_utc)
                .ok
        );

        // Restore storage: one typo must count as attempt 1, not trigger lockout.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let resp = session.handle_line_at(
            r#"{"action":"unlock_parent","pin":"0000"}"#,
            now_local,
            now_utc,
        );
        assert_eq!(resp.error.unwrap().code, "pin_incorrect");
        assert!(
            session
                .handle_line_at(
                    r#"{"action":"unlock_parent","pin":"4321"}"#,
                    now_local,
                    now_utc,
                )
                .ok
        );
    }

    #[test]
    fn independent_panels_do_not_overwrite_each_others_saved_changes() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut panel_a = Session::open(path.clone()).unwrap();
        let mut panel_b = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        // Panel A completes step 1.
        let r_a = panel_a.handle_line_at(
            r#"{"id":"a1","action":"toggle_step","routineId":"morning","stepId":"brush-teeth-am"}"#,
            now_local,
            now_utc,
        );
        assert!(r_a.ok);
        assert_eq!(r_a.data.unwrap()["snapshot"]["activeChild"]["starBalance"], 1);

        // Panel B (which opened before Panel A's save) completes step 2.
        let r_b = panel_b.handle_line_at(
            r#"{"id":"b1","action":"toggle_step","routineId":"morning","stepId":"get-dressed"}"#,
            now_local,
            now_utc,
        );
        assert!(r_b.ok);
        let b_snap = r_b.data.unwrap()["snapshot"].clone();
        assert_eq!(b_snap["activeChild"]["starBalance"], 2);

        // Panel A's subsequent snapshot reload sees both completed steps.
        let r_snap = panel_a.handle_line_at(
            r#"{"id":"a2","action":"get_snapshot"}"#,
            now_local,
            now_utc,
        );
        assert!(r_snap.ok);
        assert_eq!(r_snap.data.unwrap()["activeChild"]["starBalance"], 2);
    }

    #[test]
    fn explicit_child_id_targets_displayed_child_after_other_panel_switches() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut panel_a = Session::open(path.clone()).unwrap();
        let mut panel_b = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        let snap_a = panel_a
            .handle_line_at(r#"{"action":"get_snapshot"}"#, now_local, now_utc)
            .data
            .unwrap();
        let first_child_id = snap_a["activeChildId"].as_str().unwrap().to_string();

        // Panel B configures PIN and adds a second child (making child 2 active on disk).
        assert!(
            panel_b
                .handle_line_at(r#"{"action":"set_pin","pin":"1234"}"#, now_local, now_utc)
                .ok
        );
        let added = panel_b.handle_line_at(
            r#"{"action":"add_child","name":"Sam","pin":"1234"}"#,
            now_local,
            now_utc,
        );
        assert!(added.ok);
        let second_child_id = added.data.unwrap()["activeChildId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(first_child_id, second_child_id);

        // Panel A submits a step completion with its displayed child's ID.
        let req = format!(
            r#"{{"action":"toggle_step","childId":"{first_child_id}","routineId":"morning","stepId":"brush-teeth-am","completed":true}}"#
        );
        let r_a = panel_a.handle_line_at(&req, now_local, now_utc);
        assert!(r_a.ok);

        let snap = r_a.data.unwrap()["snapshot"].clone();
        let children = snap["children"].as_array().unwrap();
        let first = children.iter().find(|c| c["id"] == first_child_id).unwrap();
        let second = children.iter().find(|c| c["id"] == second_child_id).unwrap();
        assert_eq!(first["starBalance"], 1);
        assert_eq!(second["starBalance"], 0);
    }

    #[test]
    fn countdown_completion_does_not_undo_step_completed_by_another_panel() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut panel_a = Session::open(path.clone()).unwrap();
        let mut panel_b = Session::open(path.clone()).unwrap();
        let now_local = sample_local();
        let now_utc = Utc::now();

        let snap_a = panel_a
            .handle_line_at(r#"{"action":"get_snapshot"}"#, now_local, now_utc)
            .data
            .unwrap();
        let child_id = snap_a["activeChildId"].as_str().unwrap().to_string();

        // Panel B completes the timed step first.
        let r_b = panel_b.handle_line_at(
            &format!(
                r#"{{"action":"toggle_step","childId":"{child_id}","routineId":"morning","stepId":"brush-teeth-am","completed":true}}"#
            ),
            now_local,
            now_utc,
        );
        assert!(r_b.ok);
        assert_eq!(r_b.data.unwrap()["outcome"]["balanceAfter"], 1);

        // Panel A's countdown finishes and requests completed=true: must be a no-op, not undo.
        let r_a = panel_a.handle_line_at(
            &format!(
                r#"{{"action":"toggle_step","childId":"{child_id}","routineId":"morning","stepId":"brush-teeth-am","completed":true}}"#
            ),
            now_local,
            now_utc,
        );
        assert!(r_a.ok);
        let data = r_a.data.unwrap();
        assert_eq!(data["outcome"]["completed"], true);
        assert_eq!(data["outcome"]["starsDelta"], 0);
        assert_eq!(data["outcome"]["balanceAfter"], 1);
        assert_eq!(data["snapshot"]["activeChild"]["starBalance"], 1);
    }
}
