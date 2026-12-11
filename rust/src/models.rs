use chrono::{DateTime, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_LABEL_LEN: usize = 80;
pub const MAX_NOTE_LEN: usize = 160;
pub const MAX_ICON_LEN: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub schema_version: u32,
    pub active_child_id: Option<String>,
    pub parent_pin: Option<ParentPinRecord>,
    pub children: Vec<ChildProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParentPinRecord {
    pub hash: String,
    #[serde(default)]
    pub failed_attempts: u32,
    #[serde(default)]
    pub lockout_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChildProfile {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub accent_color: String,
    pub routines: Vec<Routine>,
    pub rewards: Vec<RewardItem>,
    #[serde(default)]
    pub day_logs: BTreeMap<String, DayLog>,
    #[serde(default)]
    pub ledger: Vec<LedgerEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub schedule: ScheduleWindow,
    #[serde(default)]
    pub completion_bonus_stars: u32,
    pub steps: Vec<RoutineStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineStep {
    pub id: String,
    pub label: String,
    pub icon: String,
    #[serde(default)]
    pub duration_secs: Option<u32>,
    #[serde(default = "default_step_stars")]
    pub stars: u32,
}

fn default_step_stars() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleWindow {
    pub days: DayFilter,
    /// Minutes from midnight (0..=1439)
    pub start_minute: u16,
    /// Minutes from midnight (0..=1439)
    pub end_minute: u16,
    #[serde(default = "default_true")]
    pub reminder_enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "days", rename_all = "camelCase")]
pub enum DayFilter {
    All,
    Weekdays,
    Weekend,
    /// ISO weekday numbers: 1 = Monday .. 7 = Sunday
    Custom(Vec<u8>),
}

impl DayFilter {
    pub fn matches(&self, weekday: Weekday) -> bool {
        let iso = weekday.number_from_monday() as u8;
        match self {
            DayFilter::All => true,
            DayFilter::Weekdays => (1..=5).contains(&iso),
            DayFilter::Weekend => iso == 6 || iso == 7,
            DayFilter::Custom(days) => days.contains(&iso),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DayLog {
    /// routine_id -> completed step_ids
    #[serde(default)]
    pub completed_steps: BTreeMap<String, Vec<String>>,
    /// routine_ids whose completion bonus was already awarded on this date
    #[serde(default)]
    pub bonus_awarded_routines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewardItem {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub cost_stars: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LedgerKind {
    StepCompleted,
    StepUndone,
    RoutineBonus,
    ParentAdjustment,
    RewardRedeemed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntry {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub kind: LedgerKind,
    pub delta: i64,
    pub balance_after: i64,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_id: Option<String>,
}

pub fn date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn parse_date_key(key: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(key, "%Y-%m-%d").ok()
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn sanitize_text(input: &str, max_len: usize) -> String {
    input
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

impl AppState {
    pub fn default_starter() -> Self {
        let child = ChildProfile::starter("Alex", "🦊", "#f59e0b");
        let active_child_id = Some(child.id.clone());
        Self {
            schema_version: SCHEMA_VERSION,
            active_child_id,
            parent_pin: None,
            children: vec![child],
        }
    }

    pub fn active_child(&self) -> Option<&ChildProfile> {
        if let Some(id) = &self.active_child_id
            && let Some(c) = self.children.iter().find(|c| &c.id == id)
        {
            return Some(c);
        }
        self.children.first()
    }

    pub fn active_child_mut(&mut self) -> Option<&mut ChildProfile> {
        let target_id = self
            .active_child_id
            .clone()
            .filter(|id| self.children.iter().any(|c| &c.id == id))
            .or_else(|| self.children.first().map(|c| c.id.clone()));

        if let Some(id) = target_id {
            self.children.iter_mut().find(|c| c.id == id)
        } else {
            None
        }
    }

    pub fn find_child(&self, child_id: &str) -> Option<&ChildProfile> {
        self.children.iter().find(|c| c.id == child_id)
    }

    pub fn find_child_mut(&mut self, child_id: &str) -> Option<&mut ChildProfile> {
        self.children.iter_mut().find(|c| c.id == child_id)
    }
}

impl ChildProfile {
    pub fn starter(name: &str, avatar: &str, accent_color: &str) -> Self {
        Self {
            id: new_id(),
            name: sanitize_text(name, MAX_LABEL_LEN),
            avatar: sanitize_text(avatar, MAX_ICON_LEN),
            accent_color: sanitize_text(accent_color, 16),
            routines: default_routines(),
            rewards: default_rewards(),
            day_logs: BTreeMap::new(),
            ledger: Vec::new(),
        }
    }
}

pub fn default_routines() -> Vec<Routine> {
    vec![
        Routine {
            id: "morning".to_string(),
            name: "Morning".to_string(),
            icon: "☀️".to_string(),
            schedule: ScheduleWindow {
                days: DayFilter::Weekdays,
                start_minute: 6 * 60 + 30,
                end_minute: 9 * 60,
                reminder_enabled: true,
            },
            completion_bonus_stars: 2,
            steps: vec![
                RoutineStep {
                    id: "make-bed".to_string(),
                    label: "Make bed".to_string(),
                    icon: "🛏️".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
                RoutineStep {
                    id: "get-dressed".to_string(),
                    label: "Get dressed".to_string(),
                    icon: "👕".to_string(),
                    duration_secs: Some(300),
                    stars: 1,
                },
                RoutineStep {
                    id: "eat-breakfast".to_string(),
                    label: "Eat breakfast".to_string(),
                    icon: "🥣".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
                RoutineStep {
                    id: "brush-teeth-am".to_string(),
                    label: "Brush teeth".to_string(),
                    icon: "🪥".to_string(),
                    duration_secs: Some(120),
                    stars: 1,
                },
                RoutineStep {
                    id: "pack-bag".to_string(),
                    label: "Pack school bag".to_string(),
                    icon: "🎒".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
            ],
        },
        Routine {
            id: "after-school".to_string(),
            name: "After School".to_string(),
            icon: "🎒".to_string(),
            schedule: ScheduleWindow {
                days: DayFilter::Weekdays,
                start_minute: 15 * 60,
                end_minute: 18 * 60,
                reminder_enabled: true,
            },
            completion_bonus_stars: 2,
            steps: vec![
                RoutineStep {
                    id: "unpack-lunch".to_string(),
                    label: "Unpack lunchbox".to_string(),
                    icon: "🍱".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
                RoutineStep {
                    id: "wash-hands".to_string(),
                    label: "Wash hands".to_string(),
                    icon: "🧼".to_string(),
                    duration_secs: Some(30),
                    stars: 1,
                },
                RoutineStep {
                    id: "homework-reading".to_string(),
                    label: "Homework or reading".to_string(),
                    icon: "📚".to_string(),
                    duration_secs: Some(900),
                    stars: 2,
                },
                RoutineStep {
                    id: "tidy-toys".to_string(),
                    label: "Tidy play area".to_string(),
                    icon: "🧸".to_string(),
                    duration_secs: Some(300),
                    stars: 1,
                },
            ],
        },
        Routine {
            id: "bedtime".to_string(),
            name: "Bedtime".to_string(),
            icon: "🌙".to_string(),
            schedule: ScheduleWindow {
                days: DayFilter::All,
                start_minute: 19 * 60,
                end_minute: 21 * 60,
                reminder_enabled: true,
            },
            completion_bonus_stars: 2,
            steps: vec![
                RoutineStep {
                    id: "pajamas".to_string(),
                    label: "Put on pajamas".to_string(),
                    icon: "🛌".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
                RoutineStep {
                    id: "brush-teeth-pm".to_string(),
                    label: "Brush teeth".to_string(),
                    icon: "🪥".to_string(),
                    duration_secs: Some(120),
                    stars: 1,
                },
                RoutineStep {
                    id: "story-time".to_string(),
                    label: "Story time".to_string(),
                    icon: "📖".to_string(),
                    duration_secs: Some(600),
                    stars: 1,
                },
                RoutineStep {
                    id: "lights-out".to_string(),
                    label: "Into bed".to_string(),
                    icon: "✨".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
            ],
        },
        Routine {
            id: "weekend".to_string(),
            name: "Weekend".to_string(),
            icon: "🌈".to_string(),
            schedule: ScheduleWindow {
                days: DayFilter::Weekend,
                start_minute: 8 * 60,
                end_minute: 12 * 60,
                reminder_enabled: true,
            },
            completion_bonus_stars: 3,
            steps: vec![
                RoutineStep {
                    id: "weekend-bed".to_string(),
                    label: "Make bed".to_string(),
                    icon: "🛏️".to_string(),
                    duration_secs: None,
                    stars: 1,
                },
                RoutineStep {
                    id: "weekend-teeth".to_string(),
                    label: "Brush teeth".to_string(),
                    icon: "🪥".to_string(),
                    duration_secs: Some(120),
                    stars: 1,
                },
                RoutineStep {
                    id: "tidy-room".to_string(),
                    label: "Tidy bedroom".to_string(),
                    icon: "🧹".to_string(),
                    duration_secs: Some(300),
                    stars: 2,
                },
                RoutineStep {
                    id: "help-family".to_string(),
                    label: "Help with a family chore".to_string(),
                    icon: "🤝".to_string(),
                    duration_secs: None,
                    stars: 2,
                },
            ],
        },
    ]
}

pub fn default_rewards() -> Vec<RewardItem> {
    vec![
        RewardItem {
            id: "extra-story".to_string(),
            title: "Extra bedtime story".to_string(),
            icon: "📖".to_string(),
            cost_stars: 5,
            enabled: true,
        },
        RewardItem {
            id: "pick-movie".to_string(),
            title: "Pick family movie".to_string(),
            icon: "🎬".to_string(),
            cost_stars: 10,
            enabled: true,
        },
        RewardItem {
            id: "park-trip".to_string(),
            title: "Trip to the park".to_string(),
            icon: "🛝".to_string(),
            cost_stars: 15,
            enabled: true,
        },
        RewardItem {
            id: "ice-cream".to_string(),
            title: "Ice cream treat".to_string(),
            icon: "🍦".to_string(),
            cost_stars: 20,
            enabled: true,
        },
    ]
}
