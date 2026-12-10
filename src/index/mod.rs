pub mod types;

use dashmap::DashMap;
use types::{ContentType, FileInfo, IndexEntry, MediaId, UnmatchedFile};

/// Alias lookup key. Includes content type to avoid cross-type collisions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AliasKey {
    content_type: ContentType,
    id: String,
}

pub struct MediaIndex {
    /// Entries keyed by internal (type, TMDB ID).
    entries: DashMap<MediaId, IndexEntry>,
    /// Wire ID aliases (`tt…`, `tmdb:…`) -> internal key.
    aliases: DashMap<AliasKey, MediaId>,
    unmatched: DashMap<String, UnmatchedFile>,
}

impl MediaIndex {
    pub fn new() -> Self {
        Self {
            entries: DashMap::new(),
            aliases: DashMap::new(),
            unmatched: DashMap::new(),
        }
    }

    /// Resolves a wire ID to the internal key.
    pub fn resolve(&self, content_type: &ContentType, wire_id: &str) -> Option<MediaId> {
        let key = AliasKey {
            content_type: content_type.clone(),
            id: wire_id.to_lowercase(),
        };
        self.aliases.get(&key).map(|value| value.clone())
    }

    pub fn get(&self, content_type: &ContentType, wire_id: &str) -> Option<IndexEntry> {
        let media_id = self.resolve(content_type, wire_id)?;
        self.entries.get(&media_id).map(|value| value.clone())
    }

    /// Whether a title (movie or series) already has an index entry.
    pub fn contains(&self, media_id: &MediaId) -> bool {
        self.entries.contains_key(media_id)
    }

    /// Whether a movie or episode is already indexed at `file_path`.
    pub fn contains_path(&self, file_path: &std::path::Path) -> bool {
        self.entries.iter().any(|entry| match entry.value() {
            IndexEntry::Movie(file_info) => file_info.file_path == file_path,
            IndexEntry::Series(episodes) => episodes.iter().any(|ep| ep.file_path == file_path),
        })
    }

    pub fn get_episode(
        &self,
        content_type: &ContentType,
        wire_id: &str,
        season: u16,
        episode: u16,
    ) -> Option<FileInfo> {
        let media_id = self.resolve(content_type, wire_id)?;
        let entry = self.entries.get(&media_id)?;
        match entry.value() {
            IndexEntry::Series(episodes) => episodes
                .iter()
                .find(|ep| ep.parsed.season == Some(season) && ep.parsed.episode == Some(episode))
                .cloned(),
            IndexEntry::Movie(_) => None,
        }
    }

    pub fn insert_movie(&self, file_info: FileInfo) {
        let media_id = MediaId::new(ContentType::Movie, file_info.tmdb_id);
        self.register_aliases(&media_id, &file_info);
        self.entries.insert(media_id, IndexEntry::Movie(file_info));
    }

    pub fn insert_episode(&self, file_info: FileInfo) {
        let media_id = MediaId::new(ContentType::Series, file_info.tmdb_id);
        self.register_aliases(&media_id, &file_info);
        self.entries
            .entry(media_id)
            .and_modify(|entry| {
                if let IndexEntry::Series(episodes) = entry {
                    // Re-indexing the same path should not create duplicates.
                    episodes.retain(|ep| ep.file_path != file_info.file_path);
                    episodes.push(file_info.clone());
                }
            })
            .or_insert_with(|| IndexEntry::Series(vec![file_info]));
    }

    pub fn insert_unmatched(&self, file: UnmatchedFile) {
        self.unmatched.insert(file.id.clone(), file);
    }

    pub fn get_unmatched(&self, id: &str) -> Option<UnmatchedFile> {
        self.unmatched.get(id).map(|entry| entry.value().clone())
    }

    /// All unmatched files, newest first. Files with an unknown creation time
    /// sort last, with the filename as a stable tie-breaker.
    pub fn get_all_unmatched(&self) -> Vec<UnmatchedFile> {
        let mut files: Vec<UnmatchedFile> = self
            .unmatched
            .iter()
            .map(|entry| entry.value().clone())
            .collect();
        files.sort_by(|a, b| {
            b.created
                .cmp(&a.created)
                .then_with(|| a.title.cmp(&b.title))
        });
        files
    }

    pub fn remove_movie(&self, media_id: &MediaId) {
        self.remove_entry(media_id);
    }

    pub fn remove_episode(&self, media_id: &MediaId, file_path: &std::path::Path) {
        let empty = if let Some(mut entry) = self.entries.get_mut(media_id) {
            if let IndexEntry::Series(episodes) = entry.value_mut() {
                episodes.retain(|ep| ep.file_path != file_path);
                episodes.is_empty()
            } else {
                false
            }
        } else {
            false
        };

        if empty {
            self.remove_entry(media_id);
        }
    }

    fn remove_entry(&self, media_id: &MediaId) {
        self.entries.remove(media_id);
        self.aliases.retain(|_, value| value != media_id);
    }

    /// Refresh aliases for a key (drops stale aliases after ID changes).
    fn register_aliases(&self, media_id: &MediaId, file_info: &FileInfo) {
        self.aliases.retain(|_, value| value != media_id);

        if let Some(imdb_id) = &file_info.imdb_id {
            self.aliases.insert(
                AliasKey {
                    content_type: media_id.content_type.clone(),
                    id: imdb_id.to_lowercase(),
                },
                media_id.clone(),
            );
        }

        self.aliases.insert(
            AliasKey {
                content_type: media_id.content_type.clone(),
                id: media_id.wire_id(),
            },
            media_id.clone(),
        );
    }

    pub fn remove_by_dir(&self, dir_path: &std::path::Path) {
        let movie_ids: Vec<MediaId> = self
            .entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Movie(file_info) if file_info.file_path.starts_with(dir_path) => {
                    Some(entry.key().clone())
                }
                _ => None,
            })
            .collect();

        for media_id in movie_ids {
            self.remove_movie(&media_id);
        }

        let series_removals: Vec<(MediaId, std::path::PathBuf)> = self
            .entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Series(episodes) => {
                    let paths: Vec<_> = episodes
                        .iter()
                        .filter(|ep| ep.file_path.starts_with(dir_path))
                        .map(|ep| ep.file_path.clone())
                        .collect();
                    if paths.is_empty() {
                        None
                    } else {
                        Some((entry.key().clone(), paths))
                    }
                }
                _ => None,
            })
            .flat_map(|(id, paths)| paths.into_iter().map(move |p| (id.clone(), p)))
            .collect();

        for (media_id, file_path) in series_removals {
            self.remove_episode(&media_id, &file_path);
        }

        self.remove_unmatched_by_dir(dir_path);
    }

    pub fn remove_by_path(&self, file_path: &std::path::Path) {
        let movie_ids: Vec<MediaId> = self
            .entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Movie(file_info) if file_info.file_path == file_path => {
                    Some(entry.key().clone())
                }
                _ => None,
            })
            .collect();

        for media_id in movie_ids {
            self.remove_movie(&media_id);
        }

        let series_ids: Vec<MediaId> = self
            .entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Series(episodes)
                    if episodes.iter().any(|ep| ep.file_path == file_path) =>
                {
                    Some(entry.key().clone())
                }
                _ => None,
            })
            .collect();

        for media_id in series_ids {
            self.remove_episode(&media_id, file_path);
        }

        self.remove_unmatched_by_path(file_path);
    }

    pub fn remove_unmatched_by_path(&self, file_path: &std::path::Path) {
        self.unmatched.retain(|_, file| file.file_path != file_path);
    }

    pub fn remove_unmatched_by_dir(&self, dir_path: &std::path::Path) {
        self.unmatched
            .retain(|_, file| !file.file_path.starts_with(dir_path));
    }

    pub fn clear(&self) {
        self.entries.clear();
        self.aliases.clear();
        self.unmatched.clear();
    }

    pub fn get_all_movies(&self) -> Vec<FileInfo> {
        self.entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Movie(file_info) => Some(file_info.clone()),
                IndexEntry::Series(_) => None,
            })
            .collect()
    }

    pub fn get_all_series(&self) -> Vec<FileInfo> {
        self.entries
            .iter()
            .filter_map(|entry| match entry.value() {
                IndexEntry::Series(episodes) => {
                    // Return first episode to get series metadata
                    episodes.first().cloned()
                }
                IndexEntry::Movie(_) => None,
            })
            .collect()
    }
}

impl Default for MediaIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use types::{ParsedMetadata, UnmatchedFile};

    fn movie(imdb_id: &str, tmdb_id: u64, path: &str) -> FileInfo {
        FileInfo {
            tmdb_id,
            imdb_id: Some(imdb_id.to_string()),
            title: imdb_id.to_string(),
            year: None,
            content_type: ContentType::Movie,
            file_path: PathBuf::from(path),
            parsed: ParsedMetadata {
                season: None,
                episode: None,
            },
            ..Default::default()
        }
    }

    fn tmdb_only_movie(tmdb_id: u64, path: &str) -> FileInfo {
        FileInfo {
            tmdb_id,
            imdb_id: None,
            title: format!("tmdb {}", tmdb_id),
            year: None,
            content_type: ContentType::Movie,
            file_path: PathBuf::from(path),
            parsed: ParsedMetadata {
                season: None,
                episode: None,
            },
            ..Default::default()
        }
    }

    fn episode(imdb_id: &str, tmdb_id: u64, path: &str, season: u16, ep: u16) -> FileInfo {
        FileInfo {
            tmdb_id,
            imdb_id: Some(imdb_id.to_string()),
            title: imdb_id.to_string(),
            year: None,
            content_type: ContentType::Series,
            file_path: PathBuf::from(path),
            parsed: ParsedMetadata {
                season: Some(season),
                episode: Some(ep),
            },
            ..Default::default()
        }
    }

    #[test]
    fn insert_and_get_movie_by_imdb_alias() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000001", 1, "/a.mkv"));
        let entry = index.get(&ContentType::Movie, "tt0000001").unwrap();
        assert!(matches!(entry, IndexEntry::Movie(_)));
        assert!(index.get(&ContentType::Movie, "tt0000002").is_none());
    }

    #[test]
    fn insert_and_get_movie_by_tmdb_alias() {
        let index = MediaIndex::new();
        index.insert_movie(tmdb_only_movie(341801, "/a.mkv"));
        let entry = index.get(&ContentType::Movie, "tmdb:341801").unwrap();
        match entry {
            IndexEntry::Movie(file_info) => assert_eq!(file_info.tmdb_id, 341801),
            IndexEntry::Series(_) => panic!("expected a movie"),
        }
    }

    #[test]
    fn alias_resolution_validates_content_type() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000001", 1, "/a.mkv"));
        assert!(index.get(&ContentType::Series, "tt0000001").is_none());
        assert!(index.get(&ContentType::Series, "tmdb:1").is_none());
    }

    #[test]
    fn insert_and_get_episode() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000002", 2, "/s01e01.mkv", 1, 1));
        let ep = index
            .get_episode(&ContentType::Series, "tt0000002", 1, 1)
            .unwrap();
        assert_eq!(ep.parsed.season, Some(1));
        assert_eq!(ep.parsed.episode, Some(1));
        assert!(index
            .get_episode(&ContentType::Series, "tt0000002", 1, 2)
            .is_none());
    }

    #[test]
    fn get_episode_by_tmdb_alias() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000002", 2, "/s01e01.mkv", 1, 1));
        assert!(index
            .get_episode(&ContentType::Series, "tmdb:2", 1, 1)
            .is_some());
    }

    #[test]
    fn multiple_episodes_accumulate() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000003", 3, "/s01e01.mkv", 1, 1));
        index.insert_episode(episode("tt0000003", 3, "/s01e02.mkv", 1, 2));
        assert!(index
            .get_episode(&ContentType::Series, "tt0000003", 1, 1)
            .is_some());
        assert!(index
            .get_episode(&ContentType::Series, "tt0000003", 1, 2)
            .is_some());
    }

    #[test]
    fn reindexing_the_same_episode_path_does_not_duplicate_it() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000003", 3, "/s01e01.mkv", 1, 1));
        index.insert_episode(episode("tt0000003", 3, "/s01e01.mkv", 1, 1));

        let Some(IndexEntry::Series(episodes)) = index.get(&ContentType::Series, "tt0000003")
        else {
            panic!("expected a series");
        };
        assert_eq!(episodes.len(), 1);
    }

    #[test]
    fn remove_movie_removes_its_aliases() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000004", 4, "/a.mkv"));
        let media_id = MediaId::new(ContentType::Movie, 4);
        index.remove_movie(&media_id);
        assert!(index.get(&ContentType::Movie, "tt0000004").is_none());
        assert!(index.get(&ContentType::Movie, "tmdb:4").is_none());
    }

    #[test]
    fn remove_by_path_movie() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000005", 5, "/media/movie.mkv"));
        index.remove_by_path(&PathBuf::from("/media/movie.mkv"));
        assert!(index.get(&ContentType::Movie, "tt0000005").is_none());
    }

    #[test]
    fn remove_by_path_removes_only_matching_episode() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000006", 6, "/show/s01e01.mkv", 1, 1));
        index.insert_episode(episode("tt0000006", 6, "/show/s01e02.mkv", 1, 2));
        index.remove_by_path(&PathBuf::from("/show/s01e01.mkv"));
        assert!(index
            .get_episode(&ContentType::Series, "tt0000006", 1, 1)
            .is_none());
        assert!(index
            .get_episode(&ContentType::Series, "tt0000006", 1, 2)
            .is_some());
    }

    #[test]
    fn removing_the_last_episode_removes_the_series_and_aliases() {
        let index = MediaIndex::new();
        index.insert_episode(episode("tt0000006", 6, "/show/s01e01.mkv", 1, 1));
        index.remove_by_path(&PathBuf::from("/show/s01e01.mkv"));
        assert!(index.get(&ContentType::Series, "tt0000006").is_none());
        assert!(index.get(&ContentType::Series, "tmdb:6").is_none());
    }

    #[test]
    fn remove_by_dir_removes_only_files_under_dir() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000007", 7, "/media/movies/a.mkv"));
        index.insert_movie(movie("tt0000008", 8, "/media/other/b.mkv"));
        index.remove_by_dir(&PathBuf::from("/media/movies"));
        assert!(index.get(&ContentType::Movie, "tt0000007").is_none());
        assert!(index.get(&ContentType::Movie, "tt0000008").is_some());
    }

    fn unmatched(id: &str, path: &str, created: Option<u64>) -> UnmatchedFile {
        UnmatchedFile {
            id: id.to_string(),
            title: path.rsplit('/').next().unwrap_or(path).to_string(),
            file_path: PathBuf::from(path),
            created,
        }
    }

    #[test]
    fn insert_and_get_unmatched() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/recording.ts", Some(100)));

        let file = index.get_unmatched("lanio-a").unwrap();
        assert_eq!(file.title, "recording.ts");
        assert_eq!(file.created, Some(100));
        assert!(index.get_unmatched("lanio-b").is_none());
    }

    #[test]
    fn unmatched_files_are_newest_first() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/old.ts", Some(100)));
        index.insert_unmatched(unmatched("lanio-b", "/media/new.ts", Some(300)));
        index.insert_unmatched(unmatched("lanio-c", "/media/middle.ts", Some(200)));

        let ids: Vec<String> = index
            .get_all_unmatched()
            .into_iter()
            .map(|file| file.id)
            .collect();
        assert_eq!(ids, vec!["lanio-b", "lanio-c", "lanio-a"]);
    }

    #[test]
    fn unmatched_files_without_a_created_time_sort_last() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/old.ts", None));
        index.insert_unmatched(unmatched("lanio-b", "/media/new.ts", Some(300)));

        let ids: Vec<String> = index
            .get_all_unmatched()
            .into_iter()
            .map(|file| file.id)
            .collect();
        assert_eq!(ids, vec!["lanio-b", "lanio-a"]);
    }

    #[test]
    fn remove_by_path_removes_matching_unmatched_file() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/recording.ts", Some(100)));
        index.remove_by_path(&PathBuf::from("/media/recording.ts"));
        assert!(index.get_unmatched("lanio-a").is_none());
    }

    #[test]
    fn remove_by_dir_removes_unmatched_files_under_dir() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/recordings/a.ts", Some(100)));
        index.insert_unmatched(unmatched("lanio-b", "/media/other/b.ts", Some(100)));
        index.remove_by_dir(&PathBuf::from("/media/recordings"));
        assert!(index.get_unmatched("lanio-a").is_none());
        assert!(index.get_unmatched("lanio-b").is_some());
    }

    #[test]
    fn clear_removes_unmatched_files_and_aliases() {
        let index = MediaIndex::new();
        index.insert_unmatched(unmatched("lanio-a", "/media/recording.ts", Some(100)));
        index.insert_movie(movie("tt0000009", 9, "/a.mkv"));
        index.clear();
        assert!(index.get_all_unmatched().is_empty());
        assert!(index.get(&ContentType::Movie, "tt0000009").is_none());
        assert!(index.get(&ContentType::Movie, "tmdb:9").is_none());
    }

    #[test]
    fn replacing_an_entry_refreshes_its_aliases() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000010", 10, "/a.mkv"));

        let mut updated = movie("tt0000011", 10, "/a.mkv");
        updated.imdb_id = Some("tt0000011".to_string());
        index.insert_movie(updated);

        assert!(index.get(&ContentType::Movie, "tt0000010").is_none());
        assert!(index.get(&ContentType::Movie, "tt0000011").is_some());
    }

    #[test]
    fn contains_reports_existing_titles() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000020", 20, "/movie.mkv"));
        index.insert_episode(episode("tt0000021", 21, "/show/s01e01.mkv", 1, 1));

        assert!(index.contains(&MediaId::new(ContentType::Movie, 20)));
        assert!(index.contains(&MediaId::new(ContentType::Series, 21)));
        assert!(!index.contains(&MediaId::new(ContentType::Movie, 99)));
    }

    #[test]
    fn contains_path_finds_movies_and_episodes() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000020", 20, "/movie.mkv"));
        index.insert_episode(episode("tt0000021", 21, "/show/s01e01.mkv", 1, 1));

        assert!(index.contains_path(&PathBuf::from("/movie.mkv")));
        assert!(index.contains_path(&PathBuf::from("/show/s01e01.mkv")));
        assert!(!index.contains_path(&PathBuf::from("/other.mkv")));
    }

    #[test]
    fn catalog_helpers_return_file_info() {
        let index = MediaIndex::new();
        index.insert_movie(movie("tt0000012", 12, "/movie.mkv"));
        index.insert_episode(episode("tt0000013", 13, "/ep.mkv", 1, 1));

        let movies = index.get_all_movies();
        assert_eq!(movies.len(), 1);
        assert_eq!(movies[0].canonical_id(), "tt0000012");

        let series = index.get_all_series();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].canonical_id(), "tt0000013");
    }

    #[test]
    fn canonical_id_falls_back_to_prefixed_tmdb() {
        let file_info = tmdb_only_movie(341801, "/a.mkv");
        assert_eq!(file_info.canonical_id(), "tmdb:341801");
    }
}
