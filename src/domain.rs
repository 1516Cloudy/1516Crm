//! Project-scoped mutations. The caller locks the project and validates the session.
use crate::model::*;
use chrono::{NaiveDate, NaiveDateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn text(input: &Value, key: &str) -> String {
    input[key].as_str().unwrap_or_default().trim().to_owned()
}

fn required(input: &Value, key: &str, label: &str) -> Result<String, String> {
    let value = text(input, key);
    if value.is_empty() {
        return Err(format!("请填写{label}"));
    }
    Ok(value)
}

fn date(input: &Value, key: &str, label: &str) -> Result<NaiveDate, String> {
    let value = required(input, key, label)?;
    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
        .ok()
        .filter(|day| value.len() == 10 && day.to_string() == value && !value.starts_with("0000"))
        .ok_or_else(|| format!("{label}无效，请使用 YYYY-MM-DD 格式"))
}

fn change(actor: &User, detail: String) -> Change {
    Change {
        at: Utc::now(),
        actor: actor.name.clone(),
        actor_id: actor.id.clone(),
        detail,
    }
}

fn check_manager(p: &Project, actor: &User) -> Result<(), String> {
    if p.manager_id != actor.id {
        return Err("无权操作，请联系项目经理".into());
    }
    Ok(())
}

fn check_owner(manager: &str, actor: &User, owner: &str) -> Result<(), String> {
    if manager != actor.id && owner != actor.id {
        return Err("无权操作其他成员负责的事项".into());
    }
    Ok(())
}

fn member<'a>(p: &'a Project, id: &str) -> Result<&'a User, String> {
    p.members
        .iter()
        .find(|user| user.id == id && user.active)
        .ok_or_else(|| "请指定当前项目的有效成员".into())
}

fn assignee<'a>(p: &'a Project, actor: &User, input: &Value) -> Result<&'a User, String> {
    let id = required(input, "owner", "负责人")?;
    check_owner(&p.manager_id, actor, &id)?;
    member(p, &id)
}

fn source(p: &Project, input: &Value) -> Result<String, String> {
    let id = text(input, "source");
    if !id.is_empty() && !p.data.communications.iter().any(|c| c.id == id) {
        return Err("找不到关联的沟通记录".into());
    }
    Ok(id)
}

fn save_contact(p: &mut Project, actor: &User, input: &Value, edit: bool) -> Result<(), String> {
    check_manager(p, actor)?;
    let contact = Contact {
        id: if edit {
            required(input, "id", "关键人")?
        } else {
            new_id()
        },
        owner: assignee(p, actor, input)?.id.clone(),
        name: required(input, "name", "姓名")?,
        position: text(input, "position"),
        roles: text(input, "roles"),
        scope: text(input, "scope"),
        concerns: text(input, "concerns"),
        expectations: text(input, "expectations"),
        frequency: text(input, "frequency"),
    };
    if edit {
        let prior = p
            .data
            .contacts
            .iter_mut()
            .find(|c| c.id == contact.id)
            .ok_or("找不到该关键人")?;
        *prior = contact;
    } else {
        p.data.contacts.push(contact);
    }
    Ok(())
}

fn participants(p: &Project, input: &Value) -> Result<Vec<String>, String> {
    let ids = input["contacts"]
        .as_array()
        .filter(|ids| !ids.is_empty())
        .ok_or("请选择至少一位关键人")?;
    let mut contacts = Vec::new();
    for value in ids {
        let id = value.as_str().ok_or("参与人无效")?;
        if !p.data.contacts.iter().any(|contact| contact.id == id) {
            return Err("参与人不在当前项目中".into());
        }
        if !contacts.iter().any(|s| s == id) {
            contacts.push(id.to_owned());
        }
    }
    Ok(contacts)
}

fn new_plan(p: &Project, actor: &User, input: &Value, source: String) -> Result<Plan, String> {
    let date = date(input, "date", "计划日期")?;
    let owner = assignee(p, actor, input)?;
    Ok(Plan {
        id: new_id(),
        contacts: participants(p, input)?,
        date,
        original: date,
        channel: required(input, "channel", "沟通方式")?,
        goal: required(input, "goal", "沟通目标")?,
        owner: owner.id.clone(),
        status: "待沟通".into(),
        source,
        history: vec![change(
            actor,
            format!("安排于 {date} 沟通，负责人为{}", owner.name),
        )],
    })
}

fn open_plan<'a>(p: &'a mut Project, actor: &User, id: &str) -> Result<&'a mut Plan, String> {
    let plan = p
        .data
        .plans
        .iter_mut()
        .find(|plan| plan.id == id)
        .ok_or("找不到该计划")?;
    check_owner(&p.manager_id, actor, &plan.owner)?;
    if plan.status != "待沟通" {
        return Err("计划已处理，不能重复操作".into());
    }
    Ok(plan)
}

fn new_promise(
    p: &Project,
    actor: &User,
    input: &Value,
    source: String,
) -> Result<Promise, String> {
    let due = date(input, "due", "承诺期限")?;
    let owner = assignee(p, actor, input)?;
    Ok(Promise {
        id: new_id(),
        source,
        title: required(input, "title", "交付内容")?,
        owner: owner.id.clone(),
        original: due,
        due,
        standard: required(input, "standard", "完成标准")?,
        progress: String::new(),
        status: "未开始".into(),
        confirmation: None,
        history: vec![change(
            actor,
            format!("承诺于 {due} 前交付，负责人为{}", owner.name),
        )],
    })
}

fn communicate(p: &mut Project, actor: &User, input: &Value) -> Result<(), String> {
    let raw = required(input, "actual", "实际沟通时间")?;
    let actual =
        NaiveDateTime::parse_from_str(&raw, "%Y-%m-%dT%H:%M").map_err(|_| "实际沟通时间无效")?;
    if raw.len() != 16 || raw.starts_with("0000") || actual.date() > p.today {
        return Err("请填写有效的实际沟通时间，日期不能晚于今天".into());
    }
    let mut record = Communication {
        id: new_id(),
        plan_id: text(input, "plan_id"),
        actual,
        contacts: participants(p, input)?,
        channel: required(input, "channel", "沟通方式")?,
        feedback: required(input, "feedback", "沟通反馈")?,
        next: text(input, "next"),
        owner: actor.id.clone(),
    };

    // Validate both dependent records before completing the plan or mutating any collection.
    let promise = input
        .get("promise")
        .filter(|v| !v.is_null())
        .map(|v| new_promise(p, actor, v, record.id.clone()))
        .transpose()?;
    let followup = input
        .get("followup")
        .filter(|v| !v.is_null())
        .map(|v| new_plan(p, actor, v, record.id.clone()))
        .transpose()?;
    if !record.plan_id.is_empty() {
        let plan = open_plan(p, actor, &record.plan_id)?;
        record.owner.clone_from(&plan.owner);
        plan.status = "已完成".into();
        plan.history
            .push(change(actor, format!("于 {actual} 完成沟通")));
    }
    p.data.communications.push(record);
    p.data.promises.extend(promise);
    p.data.plans.extend(followup);
    Ok(())
}

fn open_promise(promise: &Promise) -> bool {
    !matches!(promise.status.as_str(), "已取消" | "已完成")
}

fn update_promise(
    p: &mut Project,
    actor: &User,
    input: &Value,
    action: &str,
) -> Result<(), String> {
    if action == "promise_cancel" {
        check_manager(p, actor)?;
    }
    let id = required(input, "id", "承诺")?;
    let item = p
        .data
        .promises
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or("找不到该承诺")?;
    check_owner(&p.manager_id, actor, &item.owner)?;
    if !open_promise(item) {
        return Err("承诺已结束，不能重复操作".into());
    }
    let detail = match action {
        "promise_update" => {
            let status = required(input, "status", "状态")?;
            if !matches!(status.as_str(), "未开始" | "进行中" | "受阻" | "待客户确认")
            {
                return Err("状态无效。关闭承诺时请填写客户确认记录".into());
            }
            item.status = status;
            item.progress = text(input, "progress");
            format!("状态更新为{}　{}", item.status, item.progress)
        }
        "promise_delay" => {
            let due = date(input, "due", "新期限")?;
            if due <= item.due {
                return Err("新期限须晚于当前期限".into());
            }
            let reason = required(input, "reason", "延期原因")?;
            let detail = format!("从 {} 延至 {due}，原因是{reason}", item.due);
            item.due = due;
            detail
        }
        "promise_close" => {
            let confirmation = Confirmation {
                confirmer: required(input, "confirmer", "确认人")?,
                date: date(input, "date", "确认日期")?,
                conclusion: required(input, "conclusion", "确认结论")?,
                evidence: required(input, "evidence", "邮件或纪要索引")?,
            };
            if confirmation.date > p.today {
                return Err("确认日期不能晚于今天".into());
            }
            let detail = format!(
                "{} 于 {} 确认完成",
                confirmation.confirmer, confirmation.date
            );
            item.confirmation = Some(confirmation);
            item.status = "已完成".into();
            detail
        }
        "promise_cancel" => {
            let reason = required(input, "reason", "双方约定取消的依据")?;
            item.status = "已取消".into();
            format!("双方已取消承诺，依据为{reason}")
        }
        _ => return Err("未知的承诺操作".into()),
    };
    item.history.push(change(actor, detail));
    Ok(())
}

fn active_risk<'a>(p: &'a mut Project, actor: &User, id: &str) -> Result<&'a mut Risk, String> {
    let risk = p
        .data
        .risks
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or("找不到该风险")?;
    check_owner(&p.manager_id, actor, &risk.owner)?;
    if !risk.result.is_empty() {
        return Err("风险已关闭".into());
    }
    Ok(risk)
}

fn save_risk(p: &mut Project, actor: &User, input: &Value, edit: bool) -> Result<(), String> {
    let level = required(input, "level", "风险等级")?;
    if !matches!(level.as_str(), "低" | "中" | "高") {
        return Err("风险等级应为低、中或高".into());
    }
    let owner = assignee(p, actor, input)?;
    let review = if text(input, "review").is_empty() {
        None
    } else {
        Some(date(input, "review", "复查日")?)
    };
    let impact = text(input, "impact");
    let response = text(input, "response");
    if level == "高" && (impact.is_empty() || response.is_empty() || review.is_none()) {
        return Err("高风险须填写影响、应对动作和复查日".into());
    }
    let fact = required(input, "fact", "风险事实")?;
    let review_text = review.map_or_else(|| "未安排".to_string(), |day| day.to_string());
    let detail = format!(
        "{level}风险　{fact}　影响：{impact}　应对：{response}　处置人：{}　复查日：{review_text}",
        owner.name
    );
    let mut risk = Risk {
        id: if edit {
            required(input, "id", "风险")?
        } else {
            new_id()
        },
        source: source(p, input)?,
        fact,
        level,
        impact,
        owner: owner.id.clone(),
        response,
        review,
        ..Risk::default()
    };
    if edit {
        let prior = active_risk(p, actor, &risk.id)?;
        risk.source.clone_from(&prior.source);
        risk.history = std::mem::take(&mut prior.history);
        risk.history.push(change(actor, detail));
        *prior = risk;
    } else {
        risk.history.push(change(actor, detail));
        p.data.risks.push(risk);
    }
    Ok(())
}

fn pending(p: &Project, from: Option<&str>) -> Vec<String> {
    let relevant = |id: &str| from.is_none_or(|owner| id == owner);
    let mut items = Vec::new();
    if let Some(owner) = from {
        for contact in &p.data.contacts {
            if contact.owner == owner {
                items.push(format!("关键人「{}」", contact.name));
            }
        }
    }
    for plan in &p.data.plans {
        if relevant(&plan.owner) && plan.status == "待沟通" {
            items.push(format!("计划「{}」", plan.goal));
        }
    }
    for item in &p.data.promises {
        if relevant(&item.owner) && open_promise(item) {
            items.push(format!("承诺「{}」", item.title));
        }
    }
    for risk in &p.data.risks {
        if relevant(&risk.owner) && risk.result.is_empty() {
            items.push(format!("风险「{}」", risk.fact));
        }
    }
    items
}

/// Called by the manager-only member removal route, before deleting the membership.
/// Completed records, communications and report snapshots retain their original owners.
pub fn handoff(p: &mut Project, from: &str, to: &str) -> Result<(), String> {
    if p.archived {
        return Err("项目已归档，只能查看".into());
    }
    if from == p.manager_id {
        return Err("请先移交项目经理职责".into());
    }
    let leaving = member(p, from)?;
    if to.is_empty() {
        let items = pending(p, Some(from));
        if !items.is_empty() {
            return Err(format!("请指定成员接手{}", items.join("、")));
        }
        return Ok(());
    }
    if from == to {
        return Err("请选择其他成员接手".into());
    }
    let receiving = member(p, to)?;
    let event = change(
        member(p, &p.manager_id)?,
        format!("由{}移交给{}", leaving.name, receiving.name),
    );
    for contact in &mut p.data.contacts {
        if contact.owner == from {
            contact.owner = to.into();
        }
    }
    for plan in &mut p.data.plans {
        if plan.owner == from && plan.status == "待沟通" {
            plan.owner = to.into();
            plan.history.push(event.clone());
        }
    }
    for item in &mut p.data.promises {
        if item.owner == from && open_promise(item) {
            item.owner = to.into();
            item.history.push(event.clone());
        }
    }
    for risk in &mut p.data.risks {
        if risk.owner == from && risk.result.is_empty() {
            risk.owner = to.into();
            risk.history.push(event.clone());
        }
    }
    Ok(())
}

pub fn apply(p: &mut Project, actor: &User, input: &Value) -> Result<(), String> {
    if !actor.active || member(p, &actor.id).is_err() {
        return Err("无权访问该项目".into());
    }
    if p.archived {
        return Err("项目已归档，只能查看".into());
    }
    let action = input["action"].as_str().ok_or("缺少操作类型")?;
    match action {
        "archive" => {
            check_manager(p, actor)?;
            let open = pending(p, None);
            if !open.is_empty() {
                return Err(format!("归档前请处理{}", open.join("、")));
            }
            p.archived = true;
        }
        "contact_add" | "contact_edit" => save_contact(p, actor, input, action == "contact_edit")?,
        "plan_add" => p
            .data
            .plans
            .push(new_plan(p, actor, input, source(p, input)?)?),
        "plan_reschedule" => {
            let plan = open_plan(p, actor, &required(input, "id", "计划")?)?;
            let day = date(input, "date", "新计划日期")?;
            let reason = required(input, "reason", "改期原因")?;
            if day == plan.date {
                return Err("请选择不同的计划日期".into());
            }
            plan.history.push(change(
                actor,
                format!("从 {} 改至 {day}，原因是{reason}", plan.date),
            ));
            plan.date = day;
        }
        "plan_cancel" => {
            let plan = open_plan(p, actor, &required(input, "id", "计划")?)?;
            let reason = required(input, "reason", "取消原因")?;
            plan.status = "已取消".into();
            plan.history
                .push(change(actor, format!("取消计划，原因是{reason}")));
        }
        "communicate" => communicate(p, actor, input)?,
        "promise_add" => p
            .data
            .promises
            .push(new_promise(p, actor, input, source(p, input)?)?),
        "promise_update" | "promise_delay" | "promise_close" | "promise_cancel" => {
            update_promise(p, actor, input, action)?
        }
        "risk_add" | "risk_edit" => save_risk(p, actor, input, action == "risk_edit")?,
        "risk_close" => {
            let risk = active_risk(p, actor, &required(input, "id", "风险")?)?;
            risk.result = required(input, "result", "处理结果")?;
            risk.history
                .push(change(actor, format!("风险已关闭，{}", risk.result)));
        }
        _ => return Err("未知操作".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(id: &str) -> User {
        User {
            id: id.into(),
            name: id.into(),
            active: true,
            ..User::default()
        }
    }

    fn project() -> Project {
        let mut p = Project {
            manager_id: "pm".into(),
            members: vec![user("pm"), user("a"), user("b")],
            today: "2026-12-23".parse().unwrap(),
            ..Project::default()
        };
        for name in ["店长", "运营总监"] {
            apply(
                &mut p,
                &user("pm"),
                &json!({"action":"contact_add","owner":"a","name":name}),
            )
            .unwrap();
        }
        p
    }

    fn submit(p: &mut Project, actor: &str, v: Value) {
        apply(p, &user(actor), &v).unwrap();
    }

    fn reject(p: &mut Project, actor: &str, v: Value) -> String {
        let before = p.clone();
        let error = apply(p, &user(actor), &v).unwrap_err();
        assert_eq!(
            *p, before,
            "failed submissions must leave the project untouched"
        );
        error
    }

    fn promise() -> Value {
        json!({"action":"promise_add","owner":"a","title":"差异清单","standard":"清单完整","due":"2026-12-23"})
    }

    fn plan(p: &Project) -> Value {
        json!({"action":"plan_add","date":"2026-12-21","goal":"对账演示","owner":"a","channel":"现场","contacts":[p.data.contacts[0].id]})
    }

    fn risk() -> Value {
        json!({"action":"risk_add","fact":"对账失败","level":"高","review":"2026-12-24","owner":"a","impact":"影响验收","response":"核对流水"})
    }

    #[test]
    fn one_meeting_completes_a_plan_and_links_both_tasks_atomically() {
        let mut p = project();
        let scheduled = plan(&p);
        submit(&mut p, "pm", scheduled);
        let id = p.data.plans[0].id.clone();
        let mut reschedule = json!({"action":"plan_reschedule","id":id,"date":"2026-12-22"});
        reject(&mut p, "a", reschedule.clone());
        reschedule["reason"] = json!("门店盘点");
        submit(&mut p, "a", reschedule);
        assert_eq!(p.data.plans[0].original.to_string(), "2026-12-21");
        assert!(p.data.plans[0].history[1].detail.contains("门店盘点"));
        let contacts: Vec<_> = p.data.contacts.iter().map(|c| c.id.clone()).collect();
        let mut meeting = json!({"action":"communicate","plan_id":id,"actual":"2026-12-22T15:30",
             "contacts":contacts,"channel":"现场","feedback":"跨班退款未显示","promise":promise(),
             "followup":{"owner":"a","date":"2026-12-25","goal":"复核","channel":"电话","contacts":["foreign"]}});
        reject(&mut p, "a", meeting.clone());
        meeting["followup"]["contacts"] = json!([contacts[1]]);
        reject(&mut p, "b", meeting.clone());
        submit(&mut p, "a", meeting.clone());
        reject(&mut p, "a", meeting);
        assert_eq!(p.data.plans[0].status, "已完成");
        let record = &p.data.communications[0];
        assert_eq!(record.contacts, contacts);
        assert_eq!(record.plan_id, id);
        assert_eq!(p.data.plans[1].source, record.id);
        assert_eq!(p.data.promises[0].source, record.id);
    }

    #[test]
    fn promise_keeps_previous_deadlines_and_requires_confirmation() {
        let mut p = project();
        submit(&mut p, "a", promise());
        let id = p.data.promises[0].id.clone();
        let update =
            json!({"action":"promise_update","id":id,"status":"待客户确认","progress":"已发送"});
        reject(&mut p, "b", update.clone());
        submit(&mut p, "a", update);
        reject(
            &mut p,
            "a",
            json!({"action":"promise_update","id":id,"status":"已完成"}),
        );
        reject(
            &mut p,
            "pm",
            json!({"action":"promise_delay","id":id,"due":"2026-12-24"}),
        );
        for due in ["2026-12-24", "2026-12-25"] {
            submit(
                &mut p,
                "a",
                json!({"action":"promise_delay","id":id,"due":due,"reason":"补收流水"}),
            );
        }
        let item = &p.data.promises[0];
        assert_eq!(item.original.to_string(), "2026-12-23");
        assert_eq!(item.due.to_string(), "2026-12-25");
        assert_eq!(item.history[3].actor_id, "a");
        assert!(item.history[3].detail.contains("2026-12-24"));
        let close = json!({"action":"promise_close","id":id,"confirmer":"运营总监","date":"2026-12-23","conclusion":"完整","evidence":"邮件 M001"});
        for field in ["confirmer", "date", "conclusion", "evidence"] {
            let mut invalid = close.clone();
            invalid[field] = json!("  ");
            reject(&mut p, "a", invalid);
        }
        submit(&mut p, "a", close.clone());
        reject(&mut p, "a", close);
        assert_eq!(
            p.data.promises[0].confirmation.as_ref().unwrap().evidence,
            "邮件 M001"
        );
    }

    #[test]
    fn manager_cancellation_is_separate_from_completion() {
        let mut p = project();
        submit(&mut p, "pm", promise());
        let id = p.data.promises[0].id.clone();
        let mut cancel = json!({"action":"promise_cancel","id":id});
        reject(&mut p, "pm", cancel.clone());
        cancel["reason"] = json!("双方纪要 M002");
        reject(&mut p, "a", cancel.clone());
        submit(&mut p, "pm", cancel);
        let item = &p.data.promises[0];
        assert_eq!(item.status, "已取消");
        assert!(item.confirmation.is_none());
        assert!(item.history.last().unwrap().detail.contains("M002"));
    }

    #[test]
    fn risk_requires_mitigation_and_result_and_rejects_owner_spoofing() {
        let mut p = project();
        for key in ["owner", "impact", "response", "review"] {
            let mut omitted = risk();
            omitted[key] = json!("");
            reject(&mut p, "pm", omitted);
        }
        submit(&mut p, "a", risk());
        let id = p.data.risks[0].id.clone();
        let mut edit = risk();
        edit["action"] = json!("risk_edit");
        edit["id"] = json!(id);
        edit["owner"] = json!("b");
        reject(&mut p, "b", edit.clone());
        submit(&mut p, "pm", edit);
        let mut close = json!({"action":"risk_close","id":id});
        reject(&mut p, "b", close.clone());
        close["result"] = json!("流水一致");
        submit(&mut p, "b", close);
        assert_eq!(p.data.risks[0].history.len(), 3);
    }

    #[test]
    fn handoff_moves_only_pending_work_and_archiving_makes_the_project_read_only() {
        let mut p = project();
        submit(&mut p, "a", promise());
        submit(&mut p, "a", risk());
        let next = plan(&p);
        submit(&mut p, "a", next.clone());
        submit(&mut p, "a", next);
        let first = p.data.plans[0].id.clone();
        submit(
            &mut p,
            "a",
            json!({"action":"plan_cancel","id":first,"reason":"改为电话"}),
        );
        let archive = json!({"action":"archive"});
        let message = reject(&mut p, "pm", archive.clone());
        for title in ["对账演示", "差异清单", "对账失败"] {
            assert!(message.contains(title));
        }
        for replacement in ["", "a", "foreign"] {
            assert!(handoff(&mut p, "a", replacement).is_err());
        }
        handoff(&mut p, "a", "b").unwrap();
        p.members.retain(|m| m.id != "a");
        assert_eq!(p.data.contacts[0].owner, "b");
        assert_eq!(p.data.plans[0].owner, "a");
        assert_eq!(p.data.plans[1].owner, "b");
        assert_eq!(p.data.promises[0].owner, "b");
        assert_eq!(p.data.risks[0].owner, "b");
        let plan = p.data.plans[1].id.clone();
        let promise_id = p.data.promises[0].id.clone();
        let risk = p.data.risks[0].id.clone();
        submit(
            &mut p,
            "b",
            json!({"action":"plan_cancel","id":plan,"reason":"已调整"}),
        );
        submit(
            &mut p,
            "pm",
            json!({"action":"promise_cancel","id":promise_id,"reason":"双方纪要"}),
        );
        submit(
            &mut p,
            "b",
            json!({"action":"risk_close","id":risk,"result":"已协调"}),
        );
        reject(&mut p, "b", archive.clone());
        submit(&mut p, "pm", archive);
        assert!(p.archived);
        reject(&mut p, "pm", promise());
        assert!(handoff(&mut p, "b", "pm").is_err());
    }

    #[test]
    fn references_and_permissions_are_project_scoped() {
        let mut p = project();
        let mut outsider = user("admin");
        outsider.admin = true;
        assert!(apply(&mut p, &outsider, &promise()).is_err());
        reject(
            &mut p,
            "a",
            json!({"action":"contact_add","name":"客户","owner":"a"}),
        );
        let mut other = promise();
        other["source"] = json!("foreign");
        reject(&mut p, "pm", other);
        let mut assignment = plan(&p);
        assignment["owner"] = json!("foreign");
        reject(&mut p, "pm", assignment);
        let mut invalid = promise();
        invalid["due"] = json!("2026-02-29");
        reject(&mut p, "pm", invalid);
    }
}
