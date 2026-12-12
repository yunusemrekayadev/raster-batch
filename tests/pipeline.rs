use anyhow::Context;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use image::{DynamicImage, ImageFormat};
use object_store::{ObjectStoreExt, path::Path};
use raster_batch::{
    api::{self, App},
    db,
    domain::{self, Artifact},
    storage::Storage,
    worker,
};
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::{env, io::Cursor};
use tower::ServiceExt;
use uuid::Uuid;

async fn send(
    router: &Router,
    method: Method,
    path: &str,
    cookie: &str,
    body: Value,
    origin: &str,
) -> Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, origin)
                .header("x-raster-workspace", "1")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn json_body(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 128 * 1024).await.unwrap()).unwrap()
}

fn source() -> Vec<u8> {
    let image = DynamicImage::new_rgb8(24, 12);
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test]
#[ignore = "requires PostgreSQL and a private S3-compatible bucket"]
async fn seals_uploads_recovers_leases_and_preserves_workspace_ownership() -> anyhow::Result<()> {
    let options = PgConnectOptions::new()
        .host(&env::var("POSTGRES_HOST")?)
        .username(&env::var("POSTGRES_USER")?)
        .database(&env::var("POSTGRES_DB")?)
        .password(&env::var("POSTGRES_PASSWORD")?);
    let admin = PgPoolOptions::new().connect_with(options.clone()).await?;
    let schema = format!("verify_{}", Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await?;
    let scope = schema.clone();
    let pool = PgPoolOptions::new()
        .after_connect(move |conn, _| {
            let schema = scope.clone();
            Box::pin(async move {
                sqlx::query("SELECT set_config('search_path', $1, false)")
                    .bind(schema)
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await?;
    sqlx::migrate!().run(&pool).await?;

    let bucket = env::var("RASTER_BUCKET")?;
    let endpoint = env::var("RASTER_INTERNAL_S3")?;
    let storage = Storage::new(
        &bucket,
        &endpoint,
        &endpoint,
        &env::var("S3_ACCESS_KEY")?,
        &env::var("S3_SECRET_KEY")?,
    )?;
    let origin = "http://workspace.test";
    let router = api::router(App {
        pool: pool.clone(),
        storage: storage.clone(),
        origin: origin.into(),
        secure: true,
    });
    assert_eq!(
        send(&router, Method::GET, "/health", "", Value::Null, origin)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let session = send(&router, Method::GET, "/jobs", "", Value::Null, origin).await;
    let raw = session
        .headers()
        .get(header::SET_COOKIE)
        .context("session cookie")?
        .to_str()?;
    assert!(raw.contains("HttpOnly") && raw.contains("SameSite=Strict") && raw.contains("Secure"));
    let cookie = raw.split(';').next().unwrap().to_owned();
    assert_eq!(json_body(session).await, json!([]));

    let source = source();
    let plan = json!({ "files": [{ "name": "Lake.png", "bytes": source.len() }], "edge": 640, "formats": ["webp", "png"] });
    assert_eq!(
        send(
            &router,
            Method::POST,
            "/jobs",
            &cookie,
            plan.clone(),
            "http://other.test"
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let created = send(&router, Method::POST, "/jobs", &cookie, plan, origin).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let tickets = json_body(created).await;
    let id = Uuid::parse_str(tickets[0]["id"].as_str().context("missing ticket")?)?;
    assert!(
        tickets[0]["upload_url"]
            .as_str()
            .unwrap()
            .contains("content-length")
    );
    let queue = format!("/jobs/{id}/queue");
    assert_eq!(
        send(&router, Method::POST, &queue, &cookie, json!({}), origin)
            .await
            .status(),
        StatusCode::CONFLICT
    );

    let staging = Path::from(domain::staging_key(id));
    storage.private.put(&staging, source.into()).await?;
    let (first, replay) = tokio::join!(
        send(&router, Method::POST, &queue, &cookie, json!({}), origin),
        send(&router, Method::POST, &queue, &cookie, json!({}), origin),
    );
    assert_eq!(first.status(), StatusCode::NO_CONTENT);
    assert_eq!(replay.status(), StatusCode::NO_CONTENT);
    storage
        .private
        .put(&staging, b"changed staging data".to_vec().into())
        .await?;

    let (left, right) = tokio::try_join!(db::claim(&pool), db::claim(&pool))?;
    let crashed = match (left, right) {
        (Some(job), None) | (None, Some(job)) => job,
        _ => panic!("one claim expected"),
    };
    assert_eq!(crashed.id, id);
    sqlx::query("UPDATE jobs SET lease_until=now()-interval '1 second' WHERE id=$1")
        .bind(id)
        .execute(&pool)
        .await?;
    assert!(worker::step(&pool, &storage).await?);
    assert!(!db::complete(&pool, &crashed, Vec::new()).await?);
    let list =
        json_body(send(&router, Method::GET, "/jobs", &cookie, Value::Null, origin).await).await;
    let row = &list[0];
    assert_eq!(row["status"], "ready");
    assert_eq!(row["attempts"], 2);
    let artifacts: Vec<Artifact> = serde_json::from_value(row["outputs"].clone())?;
    assert_eq!(artifacts.len(), 2);

    for artifact in artifacts {
        let path = Path::from(artifact.key.as_str());
        let result = storage.private.get(&path).await?.bytes().await?;
        assert_eq!((artifact.width, artifact.height), (24, 12));
        assert_eq!(domain::sha256(&result), artifact.sha256);
        assert_eq!(result.len(), artifact.bytes);
        let download = format!("/jobs/{id}/outputs/{}", artifact.format.name());
        assert_eq!(
            send(
                &router,
                Method::GET,
                &download,
                &cookie,
                Value::Null,
                origin
            )
            .await
            .status(),
            StatusCode::TEMPORARY_REDIRECT
        );
        let stranger = format!(
            "raster_workspace={}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        assert_eq!(
            send(
                &router,
                Method::GET,
                &download,
                &stranger,
                Value::Null,
                origin
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );
        storage.private.delete(&path).await?;
    }

    storage.private.delete(&staging).await?;
    storage
        .private
        .delete(&Path::from(domain::input_key(id)))
        .await?;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await?;
    Ok(())
}
