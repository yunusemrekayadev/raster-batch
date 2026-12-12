use anyhow::Context;
use axum::{
    Router,
    http::{HeaderName, HeaderValue},
    response::Redirect,
    routing::get,
};
use raster_batch::{
    api::{self, App},
    storage::Storage,
    worker,
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::{env, path::Path, time::Duration};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_target(false).init();
    let origin = setting("RASTER_ORIGIN")?;
    let public = setting("RASTER_PUBLIC_S3")?;
    let pool = PgPoolOptions::new()
        .max_connections(12)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(
            PgConnectOptions::new()
                .host(&setting("POSTGRES_HOST")?)
                .database(&setting("POSTGRES_DB")?)
                .username(&setting("POSTGRES_USER")?)
                .password(&setting("POSTGRES_PASSWORD")?),
        )
        .await?;
    sqlx::migrate!().run(&pool).await?;

    let storage = Storage::new(
        &setting("RASTER_BUCKET")?,
        &setting("RASTER_INTERNAL_S3")?,
        &public,
        &setting("S3_ACCESS_KEY")?,
        &setting("S3_SECRET_KEY")?,
    )?;
    let workers: usize = env::var("RASTER_WORKERS")
        .unwrap_or_else(|_| "2".into())
        .parse()
        .context("invalid RASTER_WORKERS")?;
    anyhow::ensure!(
        (1..=4).contains(&workers),
        "RASTER_WORKERS must be between 1 and 4"
    );
    for _ in 0..workers {
        tokio::spawn(worker::run(pool.clone(), storage.clone()));
    }

    let web = env::var("RASTER_SITE").unwrap_or_else(|_| "/app/site".into());
    let index = Path::new(&web).join("index.html");
    let policy = format!(
        "default-src 'self'; connect-src 'self' {public}; img-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'; object-src 'none'; form-action 'self'"
    );
    let router = Router::new()
        .route("/", get(|| async { Redirect::temporary("/en") }))
        .route_service("/en", ServeFile::new(&index))
        .route_service("/tr", ServeFile::new(&index))
        .nest(
            "/api",
            api::router(App {
                pool,
                storage,
                origin,
                secure: env::var("RASTER_SECURE_COOKIES").as_deref() == Ok("true"),
            }),
        )
        .fallback_service(ServeDir::new(&web).append_index_html_on_directories(false))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_str(&policy)?,
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("no-referrer"),
        ));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    tracing::info!("Raster Batch listening on :8080");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

fn setting(key: &str) -> anyhow::Result<String> {
    env::var(key).with_context(|| format!("set {key}"))
}

async fn shutdown() {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("signal handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = terminate.recv() => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
