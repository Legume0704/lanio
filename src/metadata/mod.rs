pub mod rate_limiter;
pub mod types;

use moka::future::Cache;
use rate_limiter::RateLimiter;
use std::time::Duration;
use types::{
    MediaMetadata, TmdbFindResponse, TmdbFindResult, TmdbMovieDetails, TmdbSearchResponse,
    TmdbSearchResult, TmdbTvDetails,
};

pub struct TmdbClient {
    client: reqwest::Client,
    api_key: String,
    cache: Cache<String, MediaMetadata>,
    rate_limiter: RateLimiter,
    base_url: String,
    image_base_url: String,
}

impl TmdbClient {
    pub fn new(api_key: String, base_url: String, image_base_url: String) -> Self {
        let cache = Cache::builder()
            .max_capacity(1000)
            .time_to_live(Duration::from_secs(86400)) // 24 hours
            .build();

        Self {
            client: reqwest::Client::new(),
            api_key,
            cache,
            rate_limiter: RateLimiter::new(40), // 40 requests per 10 seconds
            base_url,
            image_base_url,
        }
    }

    pub async fn search_movie(&self, title: &str, year: Option<u16>) -> Option<MediaMetadata> {
        let cache_key = format!("movie:{}:{}", title, year.unwrap_or(0));

        // Check cache first
        if let Some(cached) = self.cache.get(&cache_key).await {
            tracing::debug!("Cache hit for movie: {}", title);
            return Some(cached);
        }

        // Rate limit
        let _permit = self.rate_limiter.acquire().await;

        // Search for movie
        let url = format!("{}/search/movie", self.base_url);
        let mut params = vec![
            ("api_key", self.api_key.clone()),
            ("query", title.to_string()),
        ];
        if let Some(y) = year {
            params.push(("year", y.to_string()));
        }

        let response = self.client.get(&url).query(&params).send().await.ok()?;

        if !response.status().is_success() {
            tracing::error!("TMDB API error: {}", response.status());
            return None;
        }

        let search_response: TmdbSearchResponse = response.json().await.ok()?;

        if search_response.results.is_empty() {
            tracing::debug!("No TMDB results for movie: {}", title);
            return None;
        }

        let best = best_result_index(&search_response.results, year)?;
        let movie_id = search_response.results[best].id;

        // Get movie details to retrieve the IMDb ID when TMDB has one
        let _permit = self.rate_limiter.acquire().await;

        let url = format!("{}/movie/{}", self.base_url, movie_id);
        let response = self
            .client
            .get(&url)
            .query(&[("api_key", &self.api_key)])
            .send()
            .await
            .ok()?;

        let details: TmdbMovieDetails = response.json().await.ok()?;

        let metadata = self.movie_metadata(
            movie_id,
            &details,
            search_response.results[best].title.clone(),
        );

        tracing::debug!(
            "Found TMDB movie \"{}\" (TMDB={}, IMDb={})",
            metadata.title.as_deref().unwrap_or(title),
            metadata.tmdb_id,
            metadata.imdb_id.as_deref().unwrap_or("none")
        );

        // Cache the result
        self.cache.insert(cache_key, metadata.clone()).await;
        Some(metadata)
    }

    pub async fn search_tv_show(&self, title: &str, year: Option<u16>) -> Option<MediaMetadata> {
        let cache_key = format!("tv:{}:{}", title, year.unwrap_or(0));

        // Check cache first
        if let Some(cached) = self.cache.get(&cache_key).await {
            tracing::debug!("Cache hit for TV show: {}", title);
            return Some(cached);
        }

        // Rate limit
        let _permit = self.rate_limiter.acquire().await;

        // Search for TV show
        let url = format!("{}/search/tv", self.base_url);
        let mut params = vec![
            ("api_key", self.api_key.clone()),
            ("query", title.to_string()),
        ];
        if let Some(y) = year {
            params.push(("first_air_date_year", y.to_string()));
        }

        let response = self.client.get(&url).query(&params).send().await.ok()?;

        if !response.status().is_success() {
            tracing::error!("TMDB API error: {}", response.status());
            return None;
        }

        let search_response: TmdbSearchResponse = response.json().await.ok()?;

        if search_response.results.is_empty() {
            tracing::debug!("No TMDB results for TV show: {}", title);
            return None;
        }

        let best = best_result_index(&search_response.results, year)?;
        let tv_id = search_response.results[best].id;

        // Single call gives details + external IDs (works when IMDb is missing).
        let _permit = self.rate_limiter.acquire().await;

        let url = format!("{}/tv/{}", self.base_url, tv_id);
        let response = self
            .client
            .get(&url)
            .query(&[
                ("api_key", self.api_key.as_str()),
                ("append_to_response", "external_ids"),
            ])
            .send()
            .await
            .ok()?;

        let details: TmdbTvDetails = response.json().await.ok()?;

        let metadata =
            self.tv_metadata(tv_id, &details, search_response.results[best].title.clone());

        tracing::debug!(
            "Found TMDB series \"{}\" (TMDB={}, IMDb={})",
            metadata.title.as_deref().unwrap_or(title),
            metadata.tmdb_id,
            metadata.imdb_id.as_deref().unwrap_or("none")
        );

        // Cache the result
        self.cache.insert(cache_key, metadata.clone()).await;
        Some(metadata)
    }

    pub async fn get_metadata_by_imdb_id(&self, imdb_id: &str) -> Option<MediaMetadata> {
        let cache_key = format!("imdb:{}", imdb_id);

        // Check cache first
        if let Some(cached) = self.cache.get(&cache_key).await {
            tracing::debug!("Cache hit for IMDb ID: {}", imdb_id);
            return Some(cached);
        }

        // Rate limit
        let _permit = self.rate_limiter.acquire().await;

        // Use TMDB find endpoint with IMDb ID
        let url = format!("{}/find/{}", self.base_url, imdb_id);
        let response = self
            .client
            .get(&url)
            .query(&[
                ("api_key", self.api_key.as_str()),
                ("external_source", "imdb_id"),
            ])
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            tracing::error!("TMDB API error: {}", response.status());
            return None;
        }

        let find_response: TmdbFindResponse = response.json().await.ok()?;

        // Check movie results first, then TV results
        let metadata = if !find_response.movie_results.is_empty() {
            self.find_metadata(imdb_id, &find_response.movie_results[0])
        } else if !find_response.tv_results.is_empty() {
            self.find_metadata(imdb_id, &find_response.tv_results[0])
        } else {
            tracing::debug!("No TMDB results for IMDb ID: {}", imdb_id);
            return None;
        };

        let metadata = metadata?;

        tracing::debug!(
            "Found metadata for IMDb ID {}: \"{}\" (TMDB={})",
            imdb_id,
            metadata.title.as_deref().unwrap_or("unknown"),
            metadata.tmdb_id
        );

        // Cache the result
        self.cache.insert(cache_key, metadata.clone()).await;
        Some(metadata)
    }

    /// Looks up metadata by TMDB ID (`movie` or `tv` endpoint).
    pub async fn get_metadata_by_tmdb_id(
        &self,
        tmdb_id: u64,
        is_series: bool,
    ) -> Option<MediaMetadata> {
        let kind = if is_series { "tv" } else { "movie" };
        let cache_key = format!("tmdb:{}:{}", kind, tmdb_id);

        // Check cache first
        if let Some(cached) = self.cache.get(&cache_key).await {
            tracing::debug!("Cache hit for TMDB {} {}", kind, tmdb_id);
            return Some(cached);
        }

        // Rate limit
        let _permit = self.rate_limiter.acquire().await;

        let metadata = if is_series {
            let url = format!("{}/tv/{}", self.base_url, tmdb_id);
            let response = self
                .client
                .get(&url)
                .query(&[
                    ("api_key", self.api_key.as_str()),
                    ("append_to_response", "external_ids"),
                ])
                .send()
                .await
                .ok()?;

            if !response.status().is_success() {
                tracing::debug!("TMDB has no series with ID {}", tmdb_id);
                return None;
            }

            let details: TmdbTvDetails = response.json().await.ok()?;
            self.tv_metadata(tmdb_id, &details, None)
        } else {
            let url = format!("{}/movie/{}", self.base_url, tmdb_id);
            let response = self
                .client
                .get(&url)
                .query(&[("api_key", &self.api_key)])
                .send()
                .await
                .ok()?;

            if !response.status().is_success() {
                tracing::debug!("TMDB has no movie with ID {}", tmdb_id);
                return None;
            }

            let details: TmdbMovieDetails = response.json().await.ok()?;
            self.movie_metadata(tmdb_id, &details, None)
        };

        tracing::debug!(
            "Found TMDB {} \"{}\" (TMDB={}, IMDb={})",
            kind,
            metadata.title.as_deref().unwrap_or("unknown"),
            tmdb_id,
            metadata.imdb_id.as_deref().unwrap_or("none")
        );

        self.cache.insert(cache_key, metadata.clone()).await;
        Some(metadata)
    }

    fn find_metadata(&self, imdb_id: &str, result: &TmdbFindResult) -> Option<MediaMetadata> {
        // Need TMDB ID for the internal key.
        if result.id == 0 {
            tracing::warn!("TMDB find result for {} has no TMDB ID", imdb_id);
            return None;
        }

        let is_tv = result.first_air_date.is_some();
        let date = if is_tv {
            result.first_air_date.as_ref()
        } else {
            result.release_date.as_ref()
        };

        Some(MediaMetadata {
            tmdb_id: result.id,
            imdb_id: Some(imdb_id.to_string()),
            title: result.title.clone(),
            year: date.and_then(|date| parse_year(&Some(date.clone()))),
            overview: result.overview.clone(),
            poster_url: result
                .poster_path
                .clone()
                .map(|path| format!("{}{}", self.image_base_url, path)),
            tmdb_rating: result.vote_average,
            tmdb_votes: result.vote_count,
        })
    }

    fn movie_metadata(
        &self,
        tmdb_id: u64,
        details: &TmdbMovieDetails,
        fallback_title: Option<String>,
    ) -> MediaMetadata {
        MediaMetadata {
            tmdb_id,
            imdb_id: details.imdb_id.clone(),
            title: details.title.clone().or(fallback_title),
            year: parse_year(&details.release_date),
            overview: details.overview.clone(),
            poster_url: details
                .poster_path
                .clone()
                .map(|path| format!("{}{}", self.image_base_url, path)),
            tmdb_rating: details.vote_average,
            tmdb_votes: details.vote_count,
        }
    }

    fn tv_metadata(
        &self,
        tmdb_id: u64,
        details: &TmdbTvDetails,
        fallback_title: Option<String>,
    ) -> MediaMetadata {
        MediaMetadata {
            tmdb_id,
            imdb_id: details
                .external_ids
                .as_ref()
                .and_then(|external| external.imdb_id.clone()),
            title: details.name.clone().or(fallback_title),
            year: parse_year(&details.first_air_date),
            overview: details.overview.clone(),
            poster_url: details
                .poster_path
                .clone()
                .map(|path| format!("{}{}", self.image_base_url, path)),
            tmdb_rating: details.vote_average,
            tmdb_votes: details.vote_count,
        }
    }
}

fn parse_year(date: &Option<String>) -> Option<u16> {
    date.as_deref()?.get(..4)?.parse().ok()
}

/// Pick the search hit that best matches the year on disk.
///
/// TMDB search results are ranked by relevance/popularity, not by year. The
/// `year` / `first_air_date_year` parameter is a soft filter, so a remake, a
/// newer entry or a similarly-named title can still come back first — trusting
/// `results[0]` is how "Avatar: The Last Airbender" from 2005 gets mapped onto a
/// different 2024 series. Prefer an exact year match, otherwise the nearest one,
/// and fall back to relevance order when no candidate carries a date.
fn best_result_index(results: &[TmdbSearchResult], year: Option<u16>) -> Option<usize> {
    if results.is_empty() {
        return None;
    }

    let Some(wanted) = year else {
        return Some(0);
    };

    let mut nearest: Option<(u16, usize)> = None;
    for (index, result) in results.iter().enumerate() {
        let Some(candidate) = parse_year(&result.release_date) else {
            continue;
        };
        let distance = candidate.abs_diff(wanted);
        match nearest {
            // Strictly-less keeps the earlier (more relevant) result on ties.
            Some((best, _)) if best <= distance => {}
            _ => nearest = Some((distance, index)),
        }
    }

    Some(nearest.map_or(0, |(_, index)| index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(id: u64, release_date: Option<&str>) -> TmdbSearchResult {
        TmdbSearchResult {
            id,
            title: Some(format!("title {}", id)),
            poster_path: None,
            release_date: release_date.map(str::to_string),
        }
    }

    #[test]
    fn best_result_is_none_when_there_are_no_results() {
        assert_eq!(best_result_index(&[], Some(2005)), None);
    }

    #[test]
    fn best_result_falls_back_to_relevance_order_without_a_year() {
        let results = vec![result(1, Some("2024-02-07")), result(2, Some("2005-02-08"))];
        assert_eq!(best_result_index(&results, None), Some(0));
    }

    #[test]
    fn best_result_prefers_exact_year_over_higher_ranked_mismatch() {
        let results = vec![result(1, Some("2024-02-07")), result(2, Some("2005-02-08"))];
        assert_eq!(best_result_index(&results, Some(2005)), Some(1));
    }

    #[test]
    fn best_result_picks_nearest_year_when_nothing_matches_exactly() {
        let results = vec![result(1, Some("2024-02-07")), result(2, Some("2007-02-08"))];
        assert_eq!(best_result_index(&results, Some(2005)), Some(1));
    }

    #[test]
    fn best_result_keeps_relevance_order_on_equal_distance() {
        let results = vec![result(1, Some("2003-01-01")), result(2, Some("2007-01-01"))];
        assert_eq!(best_result_index(&results, Some(2005)), Some(0));
    }

    #[test]
    fn best_result_falls_back_when_no_candidate_has_a_date() {
        let results = vec![result(1, None), result(2, None)];
        assert_eq!(best_result_index(&results, Some(2005)), Some(0));
    }

    #[test]
    fn best_result_skips_undated_candidates() {
        let results = vec![result(1, None), result(2, Some("2005-02-08"))];
        assert_eq!(best_result_index(&results, Some(2005)), Some(1));
    }

    #[tokio::test]
    async fn search_movie_prefers_the_result_matching_the_file_year() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/search/movie")
                .query_param("query", "Avatar The Last Airbender")
                .query_param("year", "2005");
            then.status(200).json_body(serde_json::json!({
                "results": [
                    { "id": 100, "title": "Avatar: The Last Airbender", "release_date": "2024-02-07" },
                    { "id": 200, "title": "Avatar: The Last Airbender", "release_date": "2005-02-08" }
                ]
            }));
        });
        server.mock(|when, then| {
            when.method(httpmock::Method::GET).path("/movie/200");
            then.status(200).json_body(serde_json::json!({
                "id": 200,
                "imdb_id": "tt0417299",
                "title": "Avatar: The Last Airbender",
                "release_date": "2005-02-08"
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client
            .search_movie("Avatar The Last Airbender", Some(2005))
            .await
            .unwrap();

        assert_eq!(metadata.tmdb_id, 200);
        assert_eq!(metadata.imdb_id.as_deref(), Some("tt0417299"));
    }

    #[tokio::test]
    async fn search_tv_show_prefers_the_result_matching_the_file_year() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/search/tv")
                .query_param("query", "Avatar The Last Airbender")
                .query_param("first_air_date_year", "2005");
            then.status(200).json_body(serde_json::json!({
                "results": [
                    { "id": 100, "name": "Avatar: The Last Airbender", "first_air_date": "2024-02-07" },
                    { "id": 200, "name": "Avatar: The Last Airbender", "first_air_date": "2005-02-08" }
                ]
            }));
        });
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/tv/200")
                .query_param("append_to_response", "external_ids");
            then.status(200).json_body(serde_json::json!({
                "id": 200,
                "name": "Avatar: The Last Airbender",
                "first_air_date": "2005-02-08",
                "external_ids": { "imdb_id": "tt0417299" }
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client
            .search_tv_show("Avatar The Last Airbender", Some(2005))
            .await
            .unwrap();

        assert_eq!(metadata.tmdb_id, 200);
        assert_eq!(metadata.imdb_id.as_deref(), Some("tt0417299"));
    }

    #[tokio::test]
    async fn search_tv_show_accepts_a_series_without_an_imdb_id() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/search/tv")
                .query_param("query", "Room For Change");
            then.status(200).json_body(serde_json::json!({
                "results": [
                    { "id": 341801, "name": "Room For Change", "first_air_date": "2023-01-01" }
                ]
            }));
        });
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/tv/341801")
                .query_param("append_to_response", "external_ids");
            then.status(200).json_body(serde_json::json!({
                "id": 341801,
                "name": "Room For Change",
                "first_air_date": "2023-01-01",
                "external_ids": {}
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client
            .search_tv_show("Room For Change", None)
            .await
            .unwrap();

        assert_eq!(metadata.tmdb_id, 341801);
        assert_eq!(metadata.imdb_id, None);
    }

    #[tokio::test]
    async fn get_metadata_by_imdb_id_keeps_the_tmdb_id_from_find() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/find/tt1099212")
                .query_param("external_source", "imdb_id");
            then.status(200).json_body(serde_json::json!({
                "movie_results": [{
                    "id": 65754,
                    "title": "2012",
                    "overview": "A Mayan apocalypse.",
                    "release_date": "2009-11-13",
                    "poster_path": "/poster.jpg",
                    "vote_average": 6.8,
                    "vote_count": 9000
                }],
                "tv_results": []
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client.get_metadata_by_imdb_id("tt1099212").await.unwrap();

        assert_eq!(metadata.tmdb_id, 65754);
        assert_eq!(metadata.imdb_id.as_deref(), Some("tt1099212"));
    }

    #[tokio::test]
    async fn get_metadata_by_tmdb_id_uses_the_series_endpoint() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/tv/341801")
                .query_param("append_to_response", "external_ids");
            then.status(200).json_body(serde_json::json!({
                "id": 341801,
                "name": "Room For Change",
                "first_air_date": "2023-01-01",
                "external_ids": { "imdb_id": "tt0003418" }
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client.get_metadata_by_tmdb_id(341801, true).await.unwrap();

        assert_eq!(metadata.tmdb_id, 341801);
        assert_eq!(metadata.imdb_id.as_deref(), Some("tt0003418"));
    }

    #[tokio::test]
    async fn get_metadata_by_tmdb_id_uses_the_movie_endpoint() {
        let server = httpmock::MockServer::start();
        server.mock(|when, then| {
            when.method(httpmock::Method::GET).path("/movie/341801");
            then.status(200).json_body(serde_json::json!({
                "id": 341801,
                "title": "Some Movie",
                "release_date": "2023-01-01"
            }));
        });

        let client = TmdbClient::new("fake".into(), server.base_url(), "http://img".into());
        let metadata = client.get_metadata_by_tmdb_id(341801, false).await.unwrap();

        assert_eq!(metadata.tmdb_id, 341801);
        assert_eq!(metadata.imdb_id, None);
        assert_eq!(metadata.title.as_deref(), Some("Some Movie"));
    }
}
