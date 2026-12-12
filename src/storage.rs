use crate::convert::Encoded;
use crate::domain::{Artifact, MAX_BYTES, output_name, sha256, staging_key};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{SignableBody, SignableRequest, SignatureLocation, SigningSettings, sign},
    sign::v4,
};
use axum::http::{Method, Request};
use futures_util::TryStreamExt;
use object_store::{
    Attribute, AttributeValue, Attributes, ObjectStore, ObjectStoreExt, PutOptions,
    aws::{AmazonS3, AmazonS3Builder},
    path::Path,
    signer::Signer,
};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use uuid::Uuid;

#[derive(Clone)]
pub struct Storage {
    pub private: Arc<AmazonS3>,
    public: Arc<AmazonS3>,
    credentials: Credentials,
    upload_base: String,
}

impl Storage {
    pub fn new(
        bucket: &str,
        private: &str,
        public: &str,
        access: &str,
        secret: &str,
    ) -> anyhow::Result<Self> {
        let build = |endpoint: &str| {
            AmazonS3Builder::new()
                .with_bucket_name(bucket)
                .with_region("us-east-1")
                .with_access_key_id(access)
                .with_secret_access_key(secret)
                .with_endpoint(endpoint)
                .with_virtual_hosted_style_request(false)
                .with_client_options(
                    object_store::ClientOptions::new().with_timeout(Duration::from_secs(12)),
                )
                .with_allow_http(endpoint.starts_with("http://"))
                .build()
                .map(Arc::new)
        };
        Ok(Self {
            private: build(private)?,
            public: build(public)?,
            credentials: Credentials::new(access, secret, None, None, "raster-installation"),
            upload_base: format!("{}/{bucket}", public.trim_end_matches('/')),
        })
    }

    pub fn upload_url(&self, id: Uuid, bytes: i64) -> anyhow::Result<String> {
        let url = format!("{}/{}", self.upload_base, staging_key(id));
        let size = bytes.to_string();
        let identity = self.credentials.clone().into();
        let mut settings = SigningSettings::default();
        settings.signature_location = SignatureLocation::QueryParams;
        settings.expires_in = Some(Duration::from_secs(300));
        let parameters = v4::SigningParams::builder()
            .identity(&identity)
            .region("us-east-1")
            .name("s3")
            .time(SystemTime::now())
            .settings(settings)
            .build()?
            .into();
        let request = SignableRequest::new(
            "PUT",
            url.as_str(),
            [("content-length", size.as_str())].into_iter(),
            SignableBody::UnsignedPayload,
        )?;
        let (instructions, _) = sign(request, &parameters)?.into_parts();
        let mut signed = Request::put(url).body(())?;
        instructions.apply_to_request_http1x(&mut signed);
        Ok(signed.uri().to_string())
    }

    pub async fn download_url(&self, key: &str) -> anyhow::Result<String> {
        Ok(self
            .public
            .signed_url(Method::GET, &Path::from(key), Duration::from_secs(180))
            .await?
            .to_string())
    }

    pub async fn read(&self, key: String, expected: i64) -> anyhow::Result<Option<Vec<u8>>> {
        if !(1..=MAX_BYTES).contains(&expected) {
            return Ok(None);
        }
        let response = self.private.get(&Path::from(key)).await?;
        let expected = expected as usize;
        if response.meta.size != expected as u64 {
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(expected);
        let mut stream = response.into_stream();
        while let Some(chunk) = stream.try_next().await? {
            if bytes.len().saturating_add(chunk.len()) > expected {
                return Ok(None);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((bytes.len() == expected).then_some(bytes))
    }

    pub async fn put_output(
        &self,
        id: Uuid,
        lease: Uuid,
        filename: &str,
        encoded: Encoded,
    ) -> anyhow::Result<Artifact> {
        let Encoded {
            format,
            width,
            height,
            bytes,
        } = encoded;
        let digest = sha256(&bytes);
        let key = format!("output/{id}/{lease}/{digest}.{}", format.name());
        let attrs = Attributes::from_iter([
            (Attribute::ContentType, AttributeValue::from(format.mime())),
            (
                Attribute::ContentDisposition,
                format!(
                    "attachment; filename=\"{}\"",
                    output_name(filename, width, height, format)
                )
                .into(),
            ),
            (Attribute::CacheControl, "private, no-store".into()),
        ]);
        let size = bytes.len();
        self.private
            .put_opts(
                &Path::from(key.as_str()),
                bytes.into(),
                PutOptions {
                    attributes: attrs,
                    ..Default::default()
                },
            )
            .await?;
        Ok(Artifact {
            format,
            width,
            height,
            bytes: size,
            sha256: digest,
            key,
        })
    }
}
