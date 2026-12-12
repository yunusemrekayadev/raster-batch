use crate::{
    convert::{self, ConversionError, Encoded},
    db::{self, Claim},
    domain::{Artifact, Format, input_key},
    storage::Storage,
};
use sqlx::PgPool;
use std::time::Duration;

pub async fn run(pool: PgPool, storage: Storage) {
    loop {
        match step(&pool, &storage).await {
            Ok(true) => {}
            Ok(false) => tokio::time::sleep(Duration::from_millis(650)).await,
            Err(error) => {
                tracing::warn!(%error, "worker loop interrupted");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

pub async fn step(pool: &PgPool, storage: &Storage) -> anyhow::Result<bool> {
    let Some(job) = db::claim(pool).await? else {
        return Ok(false);
    };

    match process(storage, &job).await {
        Ok(outputs) => {
            if !db::complete(pool, &job, outputs).await? {
                tracing::warn!(job = %job.id, "worker lease changed before publication");
            }
        }
        Err(WorkError::Invalid) => db::fail(pool, &job, "invalid_image", false).await?,
        Err(WorkError::TooLarge) => db::fail(pool, &job, "image_too_large", false).await?,
        Err(WorkError::Transient(error)) => {
            tracing::warn!(job = %job.id, %error, "conversion will be retried if attempts remain");
            db::fail(pool, &job, "temporary", true).await?;
        }
    }
    Ok(true)
}

enum WorkError {
    Invalid,
    TooLarge,
    Transient(anyhow::Error),
}

async fn process(storage: &Storage, job: &Claim) -> Result<Vec<Artifact>, WorkError> {
    let bytes = storage
        .read(input_key(job.id), job.source_bytes)
        .await
        .map_err(WorkError::Transient)?
        .ok_or(WorkError::Invalid)?;
    let formats: Vec<Format> = job
        .formats
        .iter()
        .map(|format| match format.as_str() {
            "jpeg" => Ok(Format::Jpeg),
            "png" => Ok(Format::Png),
            "webp" => Ok(Format::Webp),
            _ => Err(WorkError::Invalid),
        })
        .collect::<Result<_, _>>()?;
    let edge = job.edge as u32;
    let encoded: Vec<Encoded> =
        tokio::task::spawn_blocking(move || convert::convert(&bytes, &formats, edge))
            .await
            .map_err(|error| WorkError::Transient(error.into()))?
            .map_err(|error| match error {
                ConversionError::Invalid => WorkError::Invalid,
                ConversionError::TooLarge => WorkError::TooLarge,
                ConversionError::Encode => WorkError::Transient(anyhow::anyhow!("encoding failed")),
            })?;

    let mut artifacts = Vec::with_capacity(encoded.len());
    for variant in encoded {
        let output = storage
            .put_output(job.id, job.lease, &job.filename, variant)
            .await
            .map_err(WorkError::Transient)?;
        artifacts.push(output);
    }
    Ok(artifacts)
}
