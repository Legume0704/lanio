use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Wire prefix for TMDB IDs (e.g. `tmdb:1234`).
pub const TMDB_ID_PREFIX: &str = "tmdb:";

/// Formats a TMDB ID as `tmdb:<id>`.
pub fn tmdb_wire_id(tmdb_id: u64) -> String {
    format!("{}{}", TMDB_ID_PREFIX, tmdb_id)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileInfo {
    /// TMDB ID (internal identity).
    #[serde(rename = "tmdbId")]
    pub tmdb_id: u64,
    /// IMDb ID when available; TMDB-only titles use `tmdb:<id>` on the wire.
    #[serde(rename = "imdbId", default, skip_serializing_if = "Option::is_none")]
    pub imdb_id: Option<String>,
    pub title: String,
    pub year: Option<u16>,
    #[serde(rename = "type")]
    pub content_type: ContentType,
    #[serde(rename = "filePath")]
    pub file_path: PathBuf,
    pub parsed: ParsedMetadata,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmdb_rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmdb_votes: Option<u32>,
}

impl FileInfo {
    /// Canonical wire ID: IMDb if present, else `tmdb:<id>`.
    pub fn canonical_id(&self) -> String {
        self.imdb_id
            .clone()
            .unwrap_or_else(|| tmdb_wire_id(self.tmdb_id))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    #[default]
    Movie,
    Series,
}

impl ContentType {
    /// Parses `movie`/`series`; `other` is handled separately.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "movie" => Some(Self::Movie),
            "series" => Some(Self::Series),
            _ => None,
        }
    }

    pub fn as_wire(&self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Series => "series",
        }
    }
}

/// Internal key for a matched title: (content type, TMDB ID).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaId {
    pub content_type: ContentType,
    pub tmdb_id: u64,
}

impl MediaId {
    pub fn new(content_type: ContentType, tmdb_id: u64) -> Self {
        Self {
            content_type,
            tmdb_id,
        }
    }

    pub fn wire_id(&self) -> String {
        tmdb_wire_id(self.tmdb_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ParsedMetadata {
    pub season: Option<u16>,
    pub episode: Option<u16>,
}

/// A scanned video file that could not be matched to a TMDB entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmatchedFile {
    /// Stable, generated ID used by the unmatched catalog and stream routes.
    pub id: String,
    /// Filename, used as the display title.
    pub title: String,
    pub file_path: PathBuf,
    /// Creation time in milliseconds since the Unix epoch, used for ordering.
    pub created: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum IndexEntry {
    Movie(FileInfo),
    Series(Vec<FileInfo>),
}
