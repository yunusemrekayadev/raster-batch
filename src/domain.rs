use serde::{Deserialize, Serialize};
use sqlx::{FromRow, types::Json};
use uuid::Uuid;

pub const MAX_FILES: usize = 8;
pub const MAX_BYTES: i64 = 8 * 1024 * 1024;
pub const EDGES: [i32; 3] = [640, 1280, 1920];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Webp,
    Jpeg,
    Png,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Jpeg => "jpeg",
            Self::Png => "png",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Webp => "image/webp",
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

#[derive(Deserialize)]
pub struct InputFile {
    pub name: String,
    pub bytes: i64,
}

#[derive(Deserialize)]
pub struct BatchInput {
    pub files: Vec<InputFile>,
    pub formats: Vec<Format>,
    pub edge: i32,
}

impl BatchInput {
    pub fn validate(&self) -> bool {
        if !(1..=MAX_FILES).contains(&self.files.len())
            || !EDGES.contains(&self.edge)
            || !(1..=3).contains(&self.formats.len())
        {
            return false;
        }

        let mut unique = std::collections::HashSet::new();
        self.formats.iter().all(|format| unique.insert(*format))
            && self.files.iter().all(|file| {
                (1..=MAX_BYTES).contains(&file.bytes)
                    && !file.name.trim().is_empty()
                    && file.name.chars().count() <= 120
                    && !file
                        .name
                        .chars()
                        .any(|ch| ch.is_control() || ch == '/' || ch == '\\')
            })
    }
}

#[derive(Debug, FromRow, Serialize)]
pub struct Job {
    pub id: Uuid,
    pub filename: String,
    pub source_bytes: i64,
    pub edge: i32,
    pub formats: Vec<String>,
    pub status: String,
    pub attempts: i32,
    pub error: Option<String>,
    pub outputs: Json<Vec<Artifact>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Artifact {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub sha256: String,
    pub key: String,
}

pub fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        digest.push(char::from(HEX[(byte >> 4) as usize]));
        digest.push(char::from(HEX[(byte & 0xf) as usize]));
    }
    digest
}

pub fn input_key(id: Uuid) -> String {
    format!("input/{id}")
}

pub fn staging_key(id: Uuid) -> String {
    format!("incoming/{id}")
}

pub fn output_name(filename: &str, width: u32, height: u32, format: Format) -> String {
    let base = filename.rsplit_once('.').map_or(filename, |(base, _)| base);
    let safe: String = base
        .chars()
        .take(64)
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let safe = safe.trim_matches('-');
    let safe = if safe.is_empty() { "raster" } else { safe };
    format!("{safe}-{width}x{height}.{}", format.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_size_filename_and_distinct_formats() {
        let mut input = BatchInput {
            files: vec![InputFile {
                name: "Göl.jpg".into(),
                bytes: MAX_BYTES,
            }],
            formats: vec![Format::Webp, Format::Png],
            edge: 640,
        };
        assert!(input.validate());
        input.files[0].bytes += 1;
        assert!(!input.validate());
        input.files[0].bytes = 1;
        input.files[0].name = "../secret".into();
        assert!(!input.validate());
        input.files[0].name = "test.jpg".into();
        input.formats.push(Format::Png);
        assert!(!input.validate());
    }

    #[test]
    fn hashes_bytes_and_builds_a_safe_download_name() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            output_name("test \"lake.jpg", 640, 360, Format::Jpeg),
            "test--lake-640x360.jpeg"
        );
    }
}
