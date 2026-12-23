use crate::model::{Project, Report, ReportItem, User};
use chrono::{Datelike, Days, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use uuid::Uuid;

/// Dates on the dashboard are relative to each project's local day.
pub fn dashboard(projects: &[Project]) -> Value {
    let mut rows = Vec::new();
    for project in projects.iter().filter(|p| !p.archived) {
        let mut push = |category: &str,
                        kind: &str,
                        id: &str,
                        owner: &str,
                        date: Option<NaiveDate>,
                        title: &str| {
            rows.push(
                json!({"project_id": project.id, "category": category, "kind": kind,
                "id": id, "owner": owner, "date": date, "title": title}),
            );
        };
        for plan in &project.data.plans {
            if plan.status == "待沟通" && plan.date <= project.today {
                let category = if plan.date < project.today {
                    "missed"
                } else {
                    "today"
                };
                push(
                    category,
                    "plan",
                    &plan.id,
                    &plan.owner,
                    Some(plan.date),
                    &plan.goal,
                );
            }
        }
        for promise in &project.data.promises {
            if matches!(promise.status.as_str(), "已完成" | "已取消") {
                continue;
            }
            let category = match (promise.due - project.today).num_days() {
                ..=-1 => "overdue",
                0..=7 => "soon",
                _ if promise.status == "待客户确认" => "waiting",
                _ => continue,
            };
            push(
                category,
                "promise",
                &promise.id,
                &promise.owner,
                Some(promise.due),
                &promise.title,
            );
        }
        for risk in &project.data.risks {
            if risk.level == "高" && risk.result.is_empty() {
                push(
                    "high",
                    "risk",
                    &risk.id,
                    &risk.owner,
                    risk.review,
                    &risk.fact,
                );
            }
        }
    }
    Value::Array(rows)
}

fn monday(day: NaiveDate) -> NaiveDate {
    day.checked_sub_days(Days::new(day.weekday().num_days_from_monday().into()))
        .unwrap_or(NaiveDate::MIN)
}

/// Capture both the link and the content. Later edits, closures or transfers must
/// not change the figures, names or details in a saved report or its export.
pub fn preview(p: &Project, week: NaiveDate) -> Vec<ReportItem> {
    let start = monday(week);
    let offset = |day: NaiveDate| (day - start).num_days();
    let name = |id: &str| {
        p.members
            .iter()
            .find(|u| u.id == id)
            .map(|u| u.name.clone())
            .or_else(|| p.data.former_members.get(id).cloned())
            .unwrap_or_else(|| "已离开成员".into())
    };
    let participants = |ids: &[String]| {
        ids.iter()
            .filter_map(|id| {
                p.data
                    .contacts
                    .iter()
                    .find(|c| c.id == *id)
                    .map(|c| c.name.as_str())
            })
            .collect::<Vec<_>>()
            .join("、")
    };
    let mut items = Vec::new();
    for c in &p.data.communications {
        if (0..7).contains(&offset(c.actual.date())) {
            items.push(ReportItem {
                category: "done".into(),
                kind: "communication".into(),
                id: c.id.clone(),
                owner: name(&c.owner),
                date: Some(c.actual.date()),
                title: c.feedback.clone(),
                status: "已沟通".into(),
                detail: format!(
                    "{} · {} · {}\n下一步：{}",
                    c.actual.format("%H:%M"),
                    c.channel,
                    participants(&c.contacts),
                    c.next
                ),
            });
        }
    }
    for plan in &p.data.plans {
        // A late review can include a next-week plan that is already missed.
        let missed = plan.status == "待沟通" && plan.date < p.today;
        let next = plan.status != "已取消" && (7..14).contains(&offset(plan.date));
        for (category, include) in [("missed", missed), ("next", next)] {
            if include {
                items.push(ReportItem {
                    category: category.into(),
                    kind: "plan".into(),
                    id: plan.id.clone(),
                    owner: name(&plan.owner),
                    date: Some(plan.date),
                    title: plan.goal.clone(),
                    status: plan.status.clone(),
                    detail: format!("{} · {}", plan.channel, participants(&plan.contacts)),
                });
            }
        }
    }
    for promise in &p.data.promises {
        let (category, date) = match promise.status.as_str() {
            "已完成" => {
                let Some(record) = &promise.confirmation else {
                    continue;
                };
                if !(0..7).contains(&offset(record.date)) {
                    continue;
                }
                ("completed", record.date)
            }
            "已取消" => {
                let Some(last) = promise.history.last() else {
                    continue;
                };
                let tz = p.timezone.parse::<Tz>().unwrap_or(chrono_tz::UTC);
                let day = last.at.with_timezone(&tz).date_naive();
                if !(0..7).contains(&offset(day)) {
                    continue;
                }
                ("canceled", day)
            }
            _ if promise.due < p.today => ("overdue", promise.due),
            _ => ("open", promise.due),
        };
        let mut detail = format!(
            "原期限：{} · 当前期限：{}\n完成标准：{}\n进展：{}",
            promise.original, promise.due, promise.standard, promise.progress
        );
        if let Some(source) = p
            .data
            .communications
            .iter()
            .find(|c| c.id == promise.source)
        {
            detail.push_str(&format!("\n原始反馈：{}", source.feedback));
        }
        if let Some(record) = &promise.confirmation {
            detail.push_str(&format!(
                "\n{} 确认：{}（{}）",
                record.confirmer, record.conclusion, record.evidence
            ));
        } else if let Some(change) = promise.history.last() {
            detail.push_str(&format!("\n最近变更：{}", change.detail));
        }
        items.push(ReportItem {
            category: category.into(),
            kind: "promise".into(),
            id: promise.id.clone(),
            owner: name(&promise.owner),
            date: Some(date),
            title: promise.title.clone(),
            status: promise.status.clone(),
            detail,
        });
    }
    for risk in &p.data.risks {
        if risk.level == "高" && risk.result.is_empty() {
            items.push(ReportItem {
                category: "high".into(),
                kind: "risk".into(),
                id: risk.id.clone(),
                owner: name(&risk.owner),
                date: risk.review,
                title: risk.fact.clone(),
                status: "高风险".into(),
                detail: format!("影响：{}\n应对动作：{}", risk.impact, risk.response),
            });
        }
    }
    items.sort_by_key(|item| item.date);
    items
}

pub fn save(p: &mut Project, actor: &User, input: &Value) -> Result<(), String> {
    if p.archived || p.manager_id != actor.id {
        return Err("仅在办项目的项目经理可保存复盘".into());
    }
    let week = input["week"]
        .as_str()
        .and_then(|s| s.parse::<NaiveDate>().ok().filter(|d| d.to_string() == s))
        .filter(|d| (1..=9999).contains(&d.year()) && monday(*d) <= monday(p.today))
        .map(monday)
        .ok_or("请选择本周或过去的一周")?;
    let conclusion = input["conclusion"].as_str().unwrap_or_default().trim();
    if conclusion.is_empty() || conclusion.chars().count() > 4000 {
        return Err("请填写复盘结论，最多 4000 字".into());
    }
    p.data.reports.push(Report {
        id: Uuid::new_v4().to_string(),
        week,
        saved_at: Utc::now(),
        author: actor.name.clone(),
        conclusion: conclusion.to_owned(),
        items: preview(p, week),
    });
    Ok(())
}

// Quoting CSV alone does not prevent spreadsheet clients from evaluating formulas.
fn safe_cell(value: &str) -> String {
    if value
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value.starts_with(['\t', '\r', '\n'])
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

pub fn csv(report: &Report) -> Result<Vec<u8>, String> {
    let mut data = b"\xEF\xBB\xBF".to_vec();
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(&mut data);
    let message = "周报导出失败";
    writer
        .write_record([
            "周一日期",
            "保存时间（UTC）",
            "复盘人",
            "分类",
            "事项",
            "负责人",
            "日期",
            "状态",
            "详情",
            "记录编号",
        ])
        .map_err(|_| message)?;
    let week = report.week.to_string();
    let saved = report.saved_at.to_rfc3339();
    let mut row = |category: &str,
                   title: &str,
                   owner: &str,
                   date: &str,
                   status: &str,
                   detail: &str,
                   id: &str| {
        writer
            .write_record(
                [
                    &week,
                    &saved,
                    &report.author,
                    category,
                    title,
                    owner,
                    date,
                    status,
                    detail,
                    id,
                ]
                .map(safe_cell),
            )
            .map_err(|_| message)
    };
    row("复盘结论", &report.conclusion, "", "", "", "", &report.id)?;
    for item in &report.items {
        let label = match item.category.as_str() {
            "done" => "已沟通",
            "missed" => "漏跟进",
            "overdue" => "逾期承诺",
            "high" => "高风险",
            "next" => "下周计划",
            "canceled" => "已取消承诺",
            "completed" => "已完成承诺",
            "open" => "其他未结承诺",
            _ => &item.category,
        };
        let date = item.date.map(|date| date.to_string()).unwrap_or_default();
        row(
            label,
            &item.title,
            &item.owner,
            &date,
            &item.status,
            &item.detail,
            &item.id,
        )?;
    }
    writer.flush().map_err(|_| message)?;
    drop(writer);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Change, Communication, Confirmation, Plan, Promise, Risk};
    use chrono::TimeDelta;

    fn day(offset: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 12, 29).unwrap() + TimeDelta::days(offset)
    }

    fn project() -> Project {
        let user = User {
            id: "pm".into(),
            name: "项目经理".into(),
            ..User::default()
        };
        Project {
            today: day(6),
            timezone: "Asia/Shanghai".into(),
            manager_id: user.id.clone(),
            members: vec![user],
            ..Project::default()
        }
    }

    fn promise(day_offset: i64, status: &str) -> Promise {
        Promise {
            owner: "pm".into(),
            status: status.into(),
            due: day(day_offset),
            original: day(day_offset),
            title: "差异清单".into(),
            ..Promise::default()
        }
    }

    #[test]
    fn reminders_use_local_day_and_include_the_seventh_day() {
        let mut p = project();
        p.data.promises = vec![
            promise(5, "待客户确认"),
            promise(6, "未开始"),
            promise(13, "进行中"),
            promise(14, "受阻"),
            promise(14, "待客户确认"),
            promise(5, "已完成"),
            promise(5, "已取消"),
        ];
        let mut archived = p.clone();
        archived.archived = true;
        let rows = dashboard(&[p, archived]);
        let labels: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["category"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["overdue", "soon", "soon", "waiting"]);
        assert_eq!(rows[0]["owner"], "pm");
    }

    #[test]
    fn week_boundaries_and_open_items_are_independent() {
        let mut p = project();
        for n in [-1, 0, 6, 7, 13, 14] {
            p.data.communications.push(Communication {
                actual: day(n).and_hms_opt(23, 59, 59).unwrap(),
                ..Communication::default()
            });
            p.data.plans.push(Plan {
                date: day(n),
                status: "待沟通".into(),
                ..Plan::default()
            });
        }
        p.data.risks.push(Risk {
            level: "高".into(),
            ..Risk::default()
        });
        p.data.risks.push(Risk {
            level: "高".into(),
            result: "解决".into(),
            ..Risk::default()
        });
        let mut canceled = promise(0, "已取消");
        canceled.history.push(Change {
            at: "2025-12-28T16:00:00Z".parse().unwrap(),
            ..Change::default()
        });
        let mut completed = promise(0, "已完成");
        completed.confirmation = Some(Confirmation {
            date: day(6),
            ..Confirmation::default()
        });
        p.data.promises = vec![canceled, completed];
        let items = preview(&p, p.today);
        let dates = |label: &str| {
            items
                .iter()
                .filter(|r| r.category == label)
                .map(|r| r.date)
                .collect::<Vec<_>>()
        };
        assert_eq!(dates("done"), [Some(day(0)), Some(day(6))]);
        assert_eq!(dates("next"), [Some(day(7)), Some(day(13))]);
        assert_eq!(dates("missed"), [Some(day(-1)), Some(day(0))]);
        assert_eq!(dates("high").len(), 1);
        assert_eq!(dates("canceled"), [Some(day(0))]);
        assert_eq!(dates("completed"), [Some(day(6))]);
        assert!(dates("overdue").is_empty());
    }

    #[test]
    fn snapshots_survive_reassignment_and_csv_roundtrips_special_characters() {
        let mut p = project();
        let actor = p.members[0].clone();
        p.data.promises.push(promise(4, "待客户确认"));
        p.data.promises[0].title = " =1+1,\"测试\"\n第二行".to_owned();
        let payload = json!({"week": p.today, "conclusion": "复核退款"});
        assert!(save(&mut p, &User::default(), &payload).is_err());
        save(&mut p, &actor, &payload).unwrap();
        p.members.clear();
        p.data.promises[0].due = day(10);
        p.data.promises[0].status = "已完成".into();
        let report = &p.data.reports[0];
        assert_eq!(report.week, day(0));
        assert_eq!(report.items[0].category, "overdue");
        assert_eq!(report.items[0].date, Some(day(4)));
        assert_eq!(report.items[0].status, "待客户确认");
        let bytes = csv(report).unwrap();
        let records: Vec<_> = csv::Reader::from_reader(bytes.as_slice())
            .records()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(&records[0][4], "复核退款");
        assert_eq!(&records[1][4], "' =1+1,\"测试\"\n第二行");
        assert_eq!(&records[1][5], "项目经理");
    }
}
