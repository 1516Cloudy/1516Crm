mod domain;
mod model;
mod reports;
mod server;

use askama::Template;
use axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderValue, StatusCode},
    middleware,
    response::{Html, Response},
    routing::get,
};
use sqlx::postgres::PgPoolOptions;
use std::{env, net::SocketAddr};

#[derive(Template)]
#[template(path = "index.html")]
struct Index<'a> {
    nav: &'a [(&'a str, &'a str, &'a str, &'a str)],
}
const NAV: &[(&str, &str, &str, &str)] = &[
    ("home", "layout-dashboard", "我的工作台", "工作区"),
    ("projects", "briefcase", "项目与客户", ""),
    ("contacts", "address-book", "客户关键人", ""),
    ("plans", "messages", "沟通计划与记录", "跟进"),
    ("promises", "checkbox", "承诺跟进", ""),
    ("risks", "alert-triangle", "风险管理", ""),
    ("reports", "report-analytics", "每周复盘", ""),
    ("users", "user-cog", "账号管理", "系统"),
];

async fn headers(mut response: Response) -> Response {
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(concat!(
            "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; ",
            "object-src 'none'; form-action 'self'"
        )),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind: SocketAddr = env::var("BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:15160".into())
        .parse()?;
    let secure = env::var("CRM_SECURE_COOKIE")
        .unwrap_or_else(|_| "true".into())
        .parse::<bool>()?;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&env::var("DATABASE_URL")?)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    let username = env::var("CRM_ADMIN_USERNAME").unwrap_or_else(|_| "admin".into());
    server::bootstrap(
        &pool,
        &username,
        &env::var("CRM_ADMIN_PASSWORD").unwrap_or_default(),
    )
    .await
    .map_err(|err| format!("初始化管理员失败，请检查 CRM_ADMIN_PASSWORD。{err}"))?;
    let db = pool.clone();
    let index = Index { nav: NAV }.render()?;
    let app = server::router(pool, secure)
        .route("/", get(move || async move { Html(index) }))
        .route(
            "/health",
            get(move || async move {
                if sqlx::query("SELECT 1").execute(&db).await.is_ok() {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        )
        .route(
            "/app.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../assets/app.css"),
                )
            }),
        )
        .route(
            "/forms.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../assets/forms.js"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../assets/app.js"),
                )
            }),
        )
        .route(
            "/icons.svg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../assets/icons.svg"),
                )
            }),
        )
        .route(
            "/crm.webp",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/webp")],
                    include_bytes!("../assets/crm.webp").as_slice(),
                )
            }),
        )
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::map_response(headers));
    let listener = tokio::net::TcpListener::bind(bind).await?;
    println!("1516客情管理 · {bind}");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
