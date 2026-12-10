mod common;

use common::{catalog_has_series, start_server, wait_until};
use httpmock::prelude::*;
use serde_json::json;
use std::time::Duration;
use tempfile::tempdir;

#[tokio::test]
async fn tmdb_tagged_series_without_imdb_is_indexed_and_streamable() {
    let tmdb = MockServer::start();
    tmdb.mock(|when, then| {
        when.method(GET)
            .path("/tv/341801")
            .query_param("api_key", "fake_key")
            .query_param("append_to_response", "external_ids");
        then.status(200).json_body(json!({
            "id": 341801,
            "name": "Room For Change",
            "overview": "Home makeover series.",
            "first_air_date": "2023-01-01",
            "poster_path": "/room.jpg",
            "vote_average": 7.2,
            "vote_count": 10,
            "external_ids": { "imdb_id": null }
        }));
    });

    let temp_media = tempdir().unwrap();
    let episode_dir = temp_media
        .path()
        .join("TV")
        .join("Room For Change")
        .join("Season 1");
    std::fs::create_dir_all(&episode_dir).unwrap();
    let episode =
        episode_dir.join("Room For Change - S01E03 - Aflevering 3 WEBDL-1080p [tmdbid-341801].mkv");
    std::fs::write(&episode, "fake video data for Room For Change S01E03").unwrap();

    let base_url = start_server(temp_media.path(), &tmdb.base_url(), None, None).await;
    let client = reqwest::Client::new();

    let in_catalog = wait_until(20, Duration::from_millis(500), || async {
        catalog_has_series(&client, &base_url, "Room For Change").await
    })
    .await;
    assert!(in_catalog, "TMDB-tagged series not found in catalog");

    let manifest: serde_json::Value = client
        .get(format!("{}/manifest.json", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let prefixes = manifest["idPrefixes"].as_array().unwrap();
    assert!(
        prefixes.iter().any(|p| p == "tmdb:"),
        "manifest missing tmdb: prefix"
    );
    let meta = manifest["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|resource| resource["name"] == "meta")
        .expect("manifest missing meta resource");
    assert!(
        meta.get("idPrefixes").is_none(),
        "meta must stay a fallback to avoid client not-found errors"
    );

    let catalog: serde_json::Value = client
        .get(format!("{}/catalog/series/lanio-series", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let meta = catalog["metas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Room For Change")
        .expect("series meta");
    assert_eq!(meta["id"], "tmdb:341801");

    let stream_resp: serde_json::Value = client
        .get(format!("{}/stream/series/tmdb:341801:1:3.json", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let stream_url = stream_resp["streams"][0]["url"]
        .as_str()
        .expect("expected stream URL");
    let body = client
        .get(stream_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "fake video data for Room For Change S01E03");

    let meta_resp: serde_json::Value = client
        .get(format!("{}/meta/series/tmdb:341801.json", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta_resp["meta"]["id"], "tmdb:341801");
    assert_eq!(meta_resp["meta"]["name"], "Room For Change");
    let videos = meta_resp["meta"]["videos"].as_array().unwrap();
    assert!(videos.iter().any(|v| v["id"] == "tmdb:341801:1:3"));
}

#[tokio::test]
async fn tmdb_alias_resolves_for_imdb_matched_movie() {
    let tmdb = MockServer::start();
    common::mock_movie(&tmdb, "Sintel", 45745, "tt1727587", None);

    let temp_media = tempdir().unwrap();
    std::fs::write(
        temp_media.path().join("Sintel.2010.1080p.mkv"),
        "fake video data for Sintel",
    )
    .unwrap();

    let base_url = start_server(temp_media.path(), &tmdb.base_url(), None, None).await;
    let client = reqwest::Client::new();

    let in_catalog = wait_until(20, Duration::from_millis(500), || async {
        common::catalog_has_movie(&client, &base_url, "Sintel").await
    })
    .await;
    assert!(in_catalog, "movie not indexed");

    // Canonical ID stays IMDb when known.
    let catalog: serde_json::Value = client
        .get(format!("{}/catalog/movie/lanio-movies", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let meta = catalog["metas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Sintel")
        .unwrap();
    assert_eq!(meta["id"], "tt1727587");

    // Both IDs resolve.
    for id in ["tt1727587", "tmdb:45745"] {
        let stream_resp: serde_json::Value = client
            .get(format!("{}/stream/movie/{}.json", base_url, id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let stream_url = stream_resp["streams"][0]["url"]
            .as_str()
            .unwrap_or_else(|| panic!("missing stream for {id}"));
        let body = client
            .get(stream_url)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(body, "fake video data for Sintel", "wrong body for {id}");
    }
}

#[tokio::test]
async fn tmdb_tagged_movie_without_imdb_uses_tmdb_canonical_id() {
    let tmdb = MockServer::start();
    tmdb.mock(|when, then| {
        when.method(GET)
            .path("/movie/999001")
            .query_param("api_key", "fake_key");
        then.status(200).json_body(json!({
            "id": 999001,
            "imdb_id": null,
            "title": "Indie Film",
            "overview": "No IMDb entry.",
            "release_date": "2024-05-01",
            "poster_path": "/indie.jpg",
            "vote_average": 6.5,
            "vote_count": 3
        }));
    });

    let temp_media = tempdir().unwrap();
    std::fs::write(
        temp_media
            .path()
            .join("Indie.Film.2024.[tmdbid-999001].mkv"),
        "fake video data for Indie Film",
    )
    .unwrap();

    let base_url = start_server(temp_media.path(), &tmdb.base_url(), None, None).await;
    let client = reqwest::Client::new();

    let in_catalog = wait_until(20, Duration::from_millis(500), || async {
        common::catalog_has_movie(&client, &base_url, "Indie Film").await
    })
    .await;
    assert!(in_catalog, "TMDB-only movie not found in catalog");

    let catalog: serde_json::Value = client
        .get(format!("{}/catalog/movie/lanio-movies", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let meta = catalog["metas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Indie Film")
        .unwrap();
    assert_eq!(meta["id"], "tmdb:999001");

    let stream_resp: serde_json::Value = client
        .get(format!("{}/stream/movie/tmdb:999001.json", base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let stream_url = stream_resp["streams"][0]["url"]
        .as_str()
        .expect("stream url");
    let body = client
        .get(stream_url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "fake video data for Indie Film");
}
