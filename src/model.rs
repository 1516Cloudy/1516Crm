use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub username: String,
    pub name: String,
    pub admin: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub customer: String,
    pub stage: String,
    pub goal: String,
    pub target: NaiveDate,
    pub escalation: String,
    pub coordinator: String,
    pub timezone: String,
    pub manager_id: String,
    pub members: Vec<User>,
    pub archived: bool,
    pub today: NaiveDate,
    pub data: Data,
    pub preview: Vec<ReportItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Data {
    pub contacts: Vec<Contact>,
    pub plans: Vec<Plan>,
    pub communications: Vec<Communication>,
    pub promises: Vec<Promise>,
    pub risks: Vec<Risk>,
    pub reports: Vec<Report>,
    #[serde(default)]
    pub former_members: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub position: String,
    pub roles: String,
    pub scope: String,
    pub concerns: String,
    pub expectations: String,
    pub frequency: String,
    pub owner: String,
}

// actor is a display name. Retain actor ID for attribution after departure.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Change {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub actor_id: String,
    pub detail: String,
}

// status: 待沟通 / 已完成 / 已取消. source is the originating communication, or empty.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub contacts: Vec<String>,
    pub date: NaiveDate,
    pub original: NaiveDate,
    pub channel: String,
    pub goal: String,
    pub owner: String,
    pub status: String,
    pub source: String,
    pub history: Vec<Change>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Communication {
    pub id: String,
    pub plan_id: String,
    pub actual: NaiveDateTime,
    pub contacts: Vec<String>,
    pub channel: String,
    pub feedback: String,
    pub next: String,
    pub owner: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Confirmation {
    pub confirmer: String,
    pub date: NaiveDate,
    pub conclusion: String,
    pub evidence: String,
}

// status: 未开始 / 进行中 / 受阻 / 待客户确认 / 已完成 / 已取消
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Promise {
    pub id: String,
    pub source: String,
    pub title: String,
    pub owner: String,
    pub original: NaiveDate,
    pub due: NaiveDate,
    pub standard: String,
    pub progress: String,
    pub status: String,
    pub confirmation: Option<Confirmation>,
    pub history: Vec<Change>,
}

// level: 低 / 中 / 高. Empty result = open, review optional for non-high.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Risk {
    pub id: String,
    pub source: String,
    pub fact: String,
    pub level: String,
    pub impact: String,
    pub owner: String,
    pub response: String,
    pub review: Option<NaiveDate>,
    pub result: String,
    pub history: Vec<Change>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Report {
    pub id: String,
    pub week: NaiveDate,
    pub saved_at: DateTime<Utc>,
    pub author: String,
    pub conclusion: String,
    pub items: Vec<ReportItem>,
}

// Report owner stores name, dashboard owner stores ID. week always Monday.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReportItem {
    pub category: String,
    pub kind: String,
    pub id: String,
    pub title: String,
    pub owner: String,
    pub date: Option<NaiveDate>,
    pub status: String,
    pub detail: String,
}
