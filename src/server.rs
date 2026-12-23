use crate::{
    domain,
    model::{Data, Project, User},
    reports,
};
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{types::Json as DbJson, PgConnection, PgPool};
use tokio::sync::Semaphore;
use uuid::Uuid;

#[derive(Clone)]
struct App {
    pool: PgPool,
    secure: bool,
}

pub fn router(pool: PgPool, secure: bool) -> Router {
    Router::new()
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/state", get(state))
        .route("/api/action", post(action))
        .route("/api/projects/{project_id}/reports/{id}/csv", get(export))
        .with_state(App { pool, secure })
}

#[derive(Debug)]
struct Error(StatusCode, String);
type Api<T> = Result<T, Error>;
type Body = Result<Json<Value>, JsonRejection>;

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

fn internal() -> Error {
    Error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "服务暂时不可用，请稍后再试".into(),
    )
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        // SQL details can contain customer data. Log only the error class.
        let code = error.as_database_error().and_then(|e| e.code());
        eprintln!(
            "数据库操作失败，错误代码 {}",
            code.as_deref().unwrap_or("unknown")
        );
        internal()
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error(StatusCode::BAD_REQUEST, message.into())
}
fn denied() -> Error {
    Error(StatusCode::FORBIDDEN, "无权执行该操作".into())
}
fn expired() -> Error {
    Error(StatusCode::UNAUTHORIZED, "请重新登录".into())
}
fn conflict(message: &str) -> Error {
    Error(StatusCode::CONFLICT, message.into())
}
fn business(message: String) -> Error {
    if message.starts_with("无权") {
        Error(StatusCode::FORBIDDEN, message)
    } else {
        invalid(message)
    }
}

fn text<'a>(body: &'a Value, key: &str) -> &'a str {
    body[key].as_str().unwrap_or("").trim()
}
fn required<'a>(body: &'a Value, key: &str, label: &str) -> Api<&'a str> {
    let value = text(body, key);
    if value.is_empty() || value.contains('\0') || value.chars().count() > 200 {
        return Err(invalid(format!("请填写{label}，不超过 200 字")));
    }
    Ok(value)
}
fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn username(raw: &str) -> Api<String> {
    let login = raw.trim().to_lowercase();
    if login.is_empty()
        || login.chars().count() > 64
        || !login
            .chars()
            .all(|c| c.is_alphanumeric() || "-_.@".contains(c))
    {
        return Err(invalid("账号使用 1 至 64 位文字、数字或 -_.@"));
    }
    Ok(login)
}

fn hash_password(password: &str) -> Api<String> {
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).map_err(|_| internal())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| internal())
}

async fn add_user(
    db: &mut PgConnection,
    login: &str,
    name: &str,
    password: &str,
    admin: bool,
) -> Api<String> {
    let login = username(login)?;
    if !(1..=80).contains(&name.trim().chars().count()) || name.contains('\0') {
        return Err(invalid("姓名长度应为 1 至 80 字"));
    }
    if !(8..=256).contains(&password.chars().count()) || password.trim().is_empty() {
        return Err(invalid("密码长度应为 8 至 256 位"));
    }
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| internal())??;
    let id = new_id();
    let result = sqlx::query(
        "INSERT INTO users(id,username,name,password_hash,admin)
         VALUES ($1,$2,$3,$4,$5) ON CONFLICT (username) DO NOTHING",
    )
    .bind(&id)
    .bind(login)
    .bind(name.trim())
    .bind(hash)
    .bind(admin)
    .execute(db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(conflict("账号已存在"));
    }
    Ok(id)
}

/// A restart must never reset an existing account's credentials or privileges.
pub async fn bootstrap(pool: &PgPool, username: &str, password: &str) -> Result<(), String> {
    async fn initialize(pool: &PgPool, username: &str, password: &str) -> Api<()> {
        let mut tx = pool.begin().await?;
        sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        let empty: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM users)")
            .fetch_one(&mut *tx)
            .await?;
        if empty {
            add_user(&mut tx, username, "系统管理员", password, true).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    initialize(pool, username, password).await.map_err(|e| e.1)
}

impl App {
    fn cookie_name(&self) -> &'static str {
        if self.secure {
            "__Host-crm1516"
        } else {
            "crm1516"
        }
    }
    fn cookie(&self, token: &str) -> String {
        let flags = if self.secure { "; Secure" } else { "" };
        let age = if token.is_empty() { 0 } else { 43200 };
        format!(
            "{}={token}; Path=/; SameSite=Strict; HttpOnly; Max-Age={age}{flags}",
            self.cookie_name()
        )
    }
    fn token(&self, headers: &HeaderMap) -> Api<Vec<u8>> {
        let value = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|c| c.to_str().ok())
            .flat_map(|c| c.split(';'))
            .filter_map(|s| s.trim().split_once('='))
            .find(|(name, _)| *name == self.cookie_name())
            .map(|(_, token)| token)
            .ok_or_else(expired)?;
        Ok(Sha256::digest(value.as_bytes()).to_vec())
    }
}

// JSON-only requests prevent cross-site form submissions, including login CSRF.
// For browsers, also reject sibling-site origins and require an exact host.
fn request(headers: &HeaderMap, body: Body, secure: bool) -> Api<Value> {
    if let Some(site) = headers.get("sec-fetch-site") {
        if site != "same-origin" && site != "none" {
            return Err(denied());
        }
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let uri = origin
            .to_str()
            .ok()
            .and_then(|s| s.parse::<Uri>().ok())
            .ok_or_else(denied)?;
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .ok_or_else(denied)?;
        if uri.scheme_str() != Some(if secure { "https" } else { "http" })
            || uri.path() != "/"
            || uri.query().is_some()
            || !uri
                .authority()
                .is_some_and(|h| h.as_str().eq_ignore_ascii_case(host))
        {
            return Err(denied());
        }
    }
    let Json(input) = body.map_err(|_| invalid("请提交有效的 JSON 数据"))?;
    if !input.is_object() {
        return Err(invalid("请提交有效的表单"));
    }
    // NUL bytes are valid JSON escapes but invalid PostgreSQL text/JSONB.
    fn has_nul(value: &Value) -> bool {
        match value {
            Value::String(s) => s.contains('\0'),
            Value::Array(list) => list.iter().any(has_nul),
            Value::Object(map) => map.values().any(has_nul),
            _ => false,
        }
    }
    if has_nul(&input) {
        return Err(invalid("表单包含不支持的字符"));
    }
    Ok(input)
}

// Bound the memory consumed by concurrent password checks on small hosts.
static LOGIN_SLOTS: Semaphore = Semaphore::const_new(4);
async fn login(State(app): State<App>, headers: HeaderMap, body: Body) -> Api<Response> {
    let input = request(&headers, body, app.secure)?;
    let login = username(text(&input, "username"))?;
    let password = input["password"].as_str().unwrap_or("").to_owned();
    let rejected = || {
        Error(
            StatusCode::UNAUTHORIZED,
            "账号或密码有误，或账号暂时不可用".into(),
        )
    };
    if password.is_empty() || password.chars().count() > 256 {
        return Err(rejected());
    }
    let _slot = LOGIN_SLOTS.try_acquire().map_err(|_| {
        Error(
            StatusCode::TOO_MANY_REQUESTS,
            "登录请求较多，请稍后再试".into(),
        )
    })?;
    let mut tx = app.pool.begin().await?;
    let user: Option<(String, String)> = sqlx::query_as(
        "SELECT id,password_hash FROM users WHERE username=$1 AND active
         AND (locked_until IS NULL OR locked_until<=now()) FOR UPDATE",
    )
    .bind(login)
    .fetch_optional(&mut *tx)
    .await?;
    let check = tokio::task::spawn_blocking(move || {
        if let Some((id, hash)) = user {
            let parsed = PasswordHash::new(&hash).map_err(|_| internal())?;
            let valid = Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok();
            Ok((id, valid))
        } else {
            hash_password(&password)?;
            Err(rejected())
        }
    })
    .await
    .map_err(|_| internal())??;
    let (user_id, valid) = check;
    if !valid {
        sqlx::query("UPDATE users SET failed_attempts=(failed_attempts+1)%8,
                 locked_until=CASE WHEN failed_attempts>=7 THEN now()+interval '5 minutes' END WHERE id=$1")
            .bind(user_id).execute(&mut *tx).await?;
        tx.commit().await?;
        return Err(rejected());
    }
    sqlx::query("UPDATE users SET failed_attempts=0,locked_until=NULL WHERE id=$1")
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at<=now()")
        .execute(&mut *tx)
        .await?;
    let token = format!("{}{}", new_id(), new_id());
    sqlx::query("INSERT INTO sessions(token_hash,user_id,csrf) VALUES ($1,$2,$3)")
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(user_id)
        .bind(new_id())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        [(header::SET_COOKIE, app.cookie(&token))],
        Json(json!({"ok":true})),
    )
        .into_response())
}

async fn authenticate(
    db: &mut PgConnection,
    app: &App,
    headers: &HeaderMap,
    mutating: bool,
) -> Api<(User, String)> {
    let (DbJson(user), csrf): (DbJson<User>, String) = sqlx::query_as(
        "SELECT to_jsonb(u),s.csrf FROM sessions s JOIN directory u ON u.id=s.user_id
         WHERE s.token_hash=$1 AND s.expires_at>now() AND u.active FOR SHARE OF u",
    )
    .bind(app.token(headers)?)
    .fetch_optional(db)
    .await?
    .ok_or_else(expired)?;
    if mutating && headers.get("x-csrf-token").and_then(|v| v.to_str().ok()) != Some(&csrf) {
        return Err(Error(
            StatusCode::FORBIDDEN,
            "安全校验失败，请刷新页面后重试".into(),
        ));
    }
    Ok((user, csrf))
}

async fn logout(State(app): State<App>, headers: HeaderMap, body: Body) -> Api<Response> {
    request(&headers, body, app.secure)?;
    let mut tx = app.pool.begin().await?;
    authenticate(&mut tx, &app, &headers, true).await?;
    sqlx::query("DELETE FROM sessions WHERE token_hash=$1")
        .bind(app.token(&headers)?)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        [(header::SET_COOKIE, app.cookie(""))],
        Json(json!({"ok":true})),
    )
        .into_response())
}

/// Authorization is part of the query, even for administrators. Membership and
/// project contents come from the same snapshot. Every write first locks this
/// project's row, then re-reads its grants under READ COMMITTED.
async fn projects(db: &mut PgConnection, actor: &str, id: Option<&str>) -> Api<Vec<Project>> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT p.*, c.name AS customer,
                (SELECT jsonb_agg(d ORDER BY d.name,d.username) FROM members m
                 JOIN directory d ON d.id=m.user_id WHERE m.project_id=p.id) AS members
         FROM projects p JOIN customers c ON c.id=p.customer_id
         JOIN members access ON access.project_id=p.id AND access.user_id=$1
         WHERE ($2::text IS NULL OR p.id=$2) ORDER BY p.archived, p.created_at, p.id",
    )
    .bind(actor)
    .bind(id)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|row| {
            let timezone: String = row.try_get("timezone")?;
            let zone = timezone.parse::<chrono_tz::Tz>().map_err(|_| internal())?;
            Ok(Project {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                customer: row.try_get("customer")?,
                stage: row.try_get("stage")?,
                goal: row.try_get("goal")?,
                target: row.try_get("target")?,
                escalation: row.try_get("escalation")?,
                coordinator: row.try_get("coordinator")?,
                timezone,
                manager_id: row.try_get("manager_id")?,
                archived: row.try_get("archived")?,
                members: row.try_get::<DbJson<Vec<User>>, _>("members")?.0,
                data: row.try_get::<DbJson<Data>, _>("data")?.0,
                today: Utc::now().with_timezone(&zone).date_naive(),
                preview: Vec::new(),
            })
        })
        .collect()
}

async fn state(State(app): State<App>, headers: HeaderMap) -> Api<Json<Value>> {
    let mut tx = app.pool.begin().await?;
    let (me, csrf) = authenticate(&mut tx, &app, &headers, false).await?;
    let mut list = projects(&mut tx, &me.id, None).await?;
    let mut users: Vec<User> =
        if me.admin || list.iter().any(|p| !p.archived && p.manager_id == me.id) {
            sqlx::query_scalar::<_, DbJson<User>>(
                "SELECT to_jsonb(d) FROM directory d WHERE $1 OR active ORDER BY name,username",
            )
            .bind(me.admin)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|u| u.0)
            .collect()
        } else {
            list.iter()
                .flat_map(|p| p.members.iter().cloned())
                .collect()
        };
    tx.commit().await?;
    users.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    users.dedup_by(|a, b| a.id == b.id);
    for p in &mut list {
        p.preview = reports::preview(p, p.today);
    }
    let dashboard = reports::dashboard(&list);
    Ok(Json(
        json!({"me":me,"csrf":csrf,"users":users,"projects":list,"dashboard":dashboard}),
    ))
}

async fn active_user(db: &mut PgConnection, id: &str) -> Api<()> {
    sqlx::query("SELECT 1 FROM users WHERE id=$1 AND active FOR SHARE")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| invalid("请指定有效的已启用账号"))?;
    Ok(())
}

async fn set_active(db: &mut PgConnection, actor: &str, input: &Value) -> Api<()> {
    let id = required(input, "id", "账号")?;
    if actor == id {
        return Err(invalid("不能停用自己的账号"));
    }
    let active = input["active"]
        .as_bool()
        .ok_or_else(|| invalid("请指定账号状态"))?;
    sqlx::query("SELECT 1 FROM users WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(|| invalid("账号不存在"))?;
    if !active {
        let assigned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM members m JOIN projects p ON p.id=m.project_id
             WHERE m.user_id=$1 AND NOT p.archived)",
        )
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
        if assigned {
            return Err(invalid("该账号仍参与在办项目，请先移交待办并移出项目"));
        }
        sqlx::query("DELETE FROM sessions WHERE user_id=$1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    sqlx::query("UPDATE users SET active=$2, failed_attempts=0, locked_until=NULL WHERE id=$1")
        .bind(id)
        .bind(active)
        .execute(db)
        .await?;
    Ok(())
}

async fn project_details(
    db: &mut PgConnection,
    input: &Value,
    existing: Option<&str>,
) -> Api<String> {
    let name = required(input, "name", "项目名称")?;
    let customer = required(input, "customer", "客户单位")?;
    let date = text(input, "target");
    let target = date
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| date.len() == 10 && !date.starts_with("0000") && d.to_string() == date)
        .ok_or_else(|| invalid("请填写有效的目标日期"))?;
    let details = ["stage", "goal", "escalation", "coordinator"].map(|key| text(input, key));
    if details
        .iter()
        .any(|s| s.chars().count() > 2000 || s.contains('\0'))
    {
        return Err(invalid("项目说明每项最多 2000 字"));
    }
    let customer_id: i64 = sqlx::query_scalar(
        "INSERT INTO customers(name) VALUES ($1)
         ON CONFLICT (name) DO UPDATE SET name=EXCLUDED.name RETURNING id",
    )
    .bind(customer)
    .fetch_one(&mut *db)
    .await?;
    let [stage, goal, escalation, coordinator] = details;
    if let Some(id) = existing {
        sqlx::query(
            "UPDATE projects SET name=$2, customer_id=$3, stage=$4, goal=$5,
             target=$6, escalation=$7, coordinator=$8 WHERE id=$1",
        )
        .bind(id)
        .bind(name)
        .bind(customer_id)
        .bind(stage)
        .bind(goal)
        .bind(target)
        .bind(escalation)
        .bind(coordinator)
        .execute(db)
        .await?;
        return Ok(id.to_owned());
    }
    let id = new_id();
    let manager = required(input, "manager_id", "项目经理")?;
    active_user(db, manager).await?;
    let timezone = input["timezone"].as_str().unwrap_or("Asia/Shanghai");
    timezone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| invalid("请选择有效的项目时区"))?;
    sqlx::query(
        "INSERT INTO projects (id,name,customer_id,stage,goal,target,escalation,
         coordinator,manager_id,timezone,data) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(&id)
    .bind(name)
    .bind(customer_id)
    .bind(stage)
    .bind(goal)
    .bind(target)
    .bind(escalation)
    .bind(coordinator)
    .bind(manager)
    .bind(timezone)
    .bind(DbJson(Data::default()))
    .execute(&mut *db)
    .await?;
    sqlx::query("INSERT INTO members(project_id,user_id) VALUES ($1,$2)")
        .bind(&id)
        .bind(manager)
        .execute(db)
        .await?;
    Ok(id)
}

async fn project_action(db: &mut PgConnection, actor: &User, input: &Value) -> Api<()> {
    let project_id = required(input, "project_id", "项目")?;
    sqlx::query(
        "SELECT p.id FROM projects p JOIN members m ON p.id=m.project_id
         WHERE p.id=$1 AND m.user_id=$2 FOR UPDATE OF p",
    )
    .bind(project_id)
    .bind(&actor.id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(denied)?;
    let mut p = projects(db, &actor.id, Some(project_id))
        .await?
        .pop()
        .ok_or_else(denied)?;
    if p.archived {
        return Err(invalid("项目已归档，历史记录只读"));
    }
    let action = text(input, "action");
    let target = text(input, "id");
    if matches!(
        action,
        "project_edit" | "manager_set" | "member_add" | "member_remove" | "report_save" | "archive"
    ) && actor.id != p.manager_id
    {
        return Err(denied());
    }
    let member = p.members.iter().find(|u| u.id == target);
    match action {
        "project_edit" => {
            project_details(db, input, Some(project_id)).await?;
            return Ok(());
        }
        "manager_set" => {
            if member.is_none() {
                return Err(invalid("请从项目成员中指定新经理"));
            }
            sqlx::query("UPDATE projects SET manager_id=$2 WHERE id=$1")
                .bind(project_id)
                .bind(target)
                .execute(db)
                .await?;
            return Ok(());
        }
        "member_add" => {
            if member.is_some() {
                return Err(invalid("该账号已经是项目成员"));
            }
            active_user(db, target).await?;
            sqlx::query("INSERT INTO members(project_id,user_id) VALUES ($1,$2)")
                .bind(project_id)
                .bind(target)
                .execute(db)
                .await?;
            return Ok(());
        }
        "member_remove" => {
            let former = member
                .filter(|user| user.id != p.manager_id)
                .ok_or_else(|| invalid("请指定项目成员，项目经理离开前需先移交管理权"))?
                .name
                .clone();
            domain::handoff(&mut p, target, text(input, "replacement")).map_err(business)?;
            p.data.former_members.insert(target.to_owned(), former);
            sqlx::query("DELETE FROM members WHERE project_id=$1 AND user_id=$2")
                .bind(project_id)
                .bind(target)
                .execute(&mut *db)
                .await?;
        }
        "report_save" => reports::save(&mut p, actor, input).map_err(business)?,
        _ => domain::apply(&mut p, actor, input).map_err(business)?,
    }
    sqlx::query("UPDATE projects SET data=$2, archived=$3 WHERE id=$1")
        .bind(project_id)
        .bind(DbJson(p.data))
        .bind(p.archived)
        .execute(db)
        .await?;
    Ok(())
}

/// The unique receipt waits for any in-flight request with the same key. A
/// rollback releases that key too. Never keep a fast digest of a password.
async fn reserve(db: &mut PgConnection, actor: &str, request: Uuid, input: &Value) -> Api<bool> {
    let mut payload = input.clone();
    if let Some(map) = payload.as_object_mut() {
        map.remove("password");
    }
    let digest = Sha256::digest(payload.to_string()).to_vec();
    let result = sqlx::query(
        "INSERT INTO receipts(actor_id,request_id,action,project_id,payload_hash)
         VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
    )
    .bind(actor)
    .bind(request)
    .bind(text(input, "action"))
    .bind(input["project_id"].as_str())
    .bind(&digest)
    .execute(&mut *db)
    .await?;
    if result.rows_affected() > 0 {
        return Ok(true);
    }
    let old: Vec<u8> =
        sqlx::query_scalar("SELECT payload_hash FROM receipts WHERE actor_id=$1 AND request_id=$2")
            .bind(actor)
            .bind(request)
            .fetch_one(db)
            .await?;
    if old != digest {
        return Err(conflict("请求编号已使用，请刷新后重试"));
    }
    Ok(false)
}

async fn audit(
    db: &mut PgConnection,
    actor: &str,
    action: &str,
    project: Option<&str>,
    subject: Option<&str>,
    request: Option<Uuid>,
) -> Api<()> {
    sqlx::query(
        "INSERT INTO audit_log(actor_id,action,project_id,subject_id,request_id)
         VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(actor)
    .bind(action)
    .bind(project)
    .bind(subject)
    .bind(request)
    .execute(db)
    .await?;
    Ok(())
}

async fn action(State(app): State<App>, headers: HeaderMap, body: Body) -> Api<Json<Value>> {
    let input = request(&headers, body, app.secure)?;
    let mut tx = app.pool.begin().await?;
    let (actor, _) = authenticate(&mut tx, &app, &headers, true).await?;
    let request = text(&input, "request_id")
        .parse::<Uuid>()
        .map_err(|_| invalid("请求编号无效，请刷新页面"))?;
    let op = required(&input, "action", "操作类型")?;
    if !reserve(&mut tx, &actor.id, request, &input).await? {
        return Ok(Json(json!({"ok":true})));
    }
    let mut subject = input["id"]
        .as_str()
        .filter(|id| Uuid::parse_str(id).is_ok())
        .map(str::to_owned);
    let mut project = None;
    match op {
        "user_add" | "user_status" | "project_add" if !actor.admin => return Err(denied()),
        "user_add" => {
            subject = Some(
                add_user(
                    &mut tx,
                    text(&input, "username"),
                    text(&input, "name"),
                    input["password"].as_str().unwrap_or(""),
                    input["admin"].as_bool().unwrap_or(false),
                )
                .await?,
            );
        }
        "user_status" => set_active(&mut tx, &actor.id, &input).await?,
        "project_add" => project = Some(project_details(&mut tx, &input, None).await?),
        _ => {
            project_action(&mut tx, &actor, &input).await?;
            project = Some(text(&input, "project_id").to_owned());
        }
    }
    audit(
        &mut tx,
        &actor.id,
        op,
        project.as_deref(),
        subject.as_deref(),
        Some(request),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true,"project_id":project})))
}

async fn export(
    State(app): State<App>,
    headers: HeaderMap,
    Path((project, id)): Path<(String, String)>,
) -> Api<Response> {
    let mut tx = app.pool.begin().await?;
    let (actor, _) = authenticate(&mut tx, &app, &headers, false).await?;
    let p = projects(&mut tx, &actor.id, Some(&project))
        .await?
        .pop()
        .ok_or_else(denied)?;
    if p.manager_id != actor.id {
        return Err(denied());
    }
    let report = p
        .data
        .reports
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Error(StatusCode::NOT_FOUND, "周报不存在".into()))?;
    let body = reports::csv(report).map_err(business)?;
    audit(
        &mut tx,
        &actor.id,
        "report_export",
        Some(&project),
        Some(&id),
        None,
    )
    .await?;
    tx.commit().await?;
    let filename = format!("attachment; filename=\"1516crm-{}.csv\"", report.week);
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (header::CONTENT_DISPOSITION, filename.as_str()),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_cross_origin_and_insecure_posts_before_login() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "crm.test:8443".parse().unwrap());
        let body = || Ok(Json(json!({"action":"test"})));
        for origin in [
            "https://unrelated.test:8443",
            "https://crm.test",
            "http://crm.test:8443",
            "null",
        ] {
            headers.insert(header::ORIGIN, origin.parse().unwrap());
            assert_eq!(
                request(&headers, body(), true).unwrap_err().0,
                StatusCode::FORBIDDEN
            );
        }
        headers.insert(header::ORIGIN, "https://crm.test:8443".parse().unwrap());
        assert!(request(&headers, body(), true).is_ok());
        headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert_eq!(
            request(&headers, body(), true).unwrap_err().0,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn secure_sessions_are_host_only_and_http_only() {
        let app = App {
            pool: PgPool::connect_lazy("postgresql://localhost/test").unwrap(),
            secure: true,
        };
        let cookie = app.cookie("example");
        assert!(cookie.starts_with("__Host-crm1516=example;"));
        for flag in [
            "Secure",
            "HttpOnly",
            "SameSite=Strict",
            "Path=/",
            "Max-Age=43200",
        ] {
            assert!(cookie.split("; ").any(|v| v == flag));
        }
        assert!(!cookie.contains("Domain="));
        assert!(app.cookie("").contains("Max-Age=0"));
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, "crm1516=example".parse().unwrap());
        assert!(app.token(&headers).is_err());
        headers.insert(header::COOKIE, "__Host-crm1516=example".parse().unwrap());
        assert_eq!(
            app.token(&headers).unwrap(),
            Sha256::digest(b"example").to_vec()
        );
    }
}
