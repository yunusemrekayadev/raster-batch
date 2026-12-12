use crate::domain::{Artifact, Job};
use sqlx::{FromRow, PgPool, types::Json};
use uuid::Uuid;

#[derive(FromRow)]
pub struct Claim {
    pub id: Uuid,
    pub lease: Uuid,
    pub filename: String,
    pub source_bytes: i64,
    pub edge: i32,
    pub formats: Vec<String>,
    pub attempts: i32,
}

pub async fn jobs(pool: &PgPool, workspace: &str) -> Result<Vec<Job>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM jobs WHERE workspace=$1 AND error IS DISTINCT FROM 'discarded' ORDER BY created_at DESC, id DESC LIMIT 50")
        .bind(workspace).fetch_all(pool).await
}

pub async fn claim(pool: &PgPool) -> Result<Option<Claim>, sqlx::Error> {
    sqlx::query("UPDATE jobs SET status='failed', error='interrupted', lease=NULL, lease_until=NULL, updated_at=now() WHERE status='processing' AND lease_until <= now() AND attempts >= 3")
        .execute(pool).await?;
    sqlx::query_as(
        r#"
        WITH next_job AS (
            SELECT id FROM jobs
            WHERE attempts < 3 AND ((status='queued' AND run_after <= now())
                OR (status='processing' AND lease_until <= now()))
            ORDER BY run_after, created_at, id FOR UPDATE SKIP LOCKED LIMIT 1
        )
        UPDATE jobs SET status='processing', attempts=attempts+1, lease=$1,
            lease_until=now() + interval '120 seconds', error=NULL, updated_at=now()
        FROM next_job WHERE jobs.id=next_job.id
        RETURNING jobs.*
    "#,
    )
    .bind(Uuid::new_v4())
    .fetch_optional(pool)
    .await
}

pub async fn complete(
    pool: &PgPool,
    job: &Claim,
    outputs: Vec<Artifact>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("UPDATE jobs SET status='ready', outputs=$3, error=NULL, lease=NULL, lease_until=NULL, updated_at=now() WHERE id=$1 AND lease=$2")
        .bind(job.id).bind(job.lease).bind(Json(outputs)).execute(pool).await?;
    Ok(result.rows_affected() == 1)
}

pub async fn fail(pool: &PgPool, job: &Claim, error: &str, retry: bool) -> Result<(), sqlx::Error> {
    let status = if retry && job.attempts < 3 {
        "queued"
    } else {
        "failed"
    };
    sqlx::query("UPDATE jobs SET status=$3, error=$4, lease=NULL, lease_until=NULL, run_after=now() + (attempts * interval '2 seconds'), updated_at=now() WHERE id=$1 AND lease=$2")
        .bind(job.id).bind(job.lease).bind(status).bind(error).execute(pool).await?;
    Ok(())
}
