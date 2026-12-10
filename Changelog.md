# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.7.0]

- Add TMDB ID support for matched files and stream lookups
  - Files tagged with a TMDB ID (for example `[tmdbid-341801]`) are indexed directly from TMDB, including titles with no IMDb ID
  - The add-on advertises the `tmdb:` ID prefix and resolves both `tt…` and `tmdb:<id>` stream requests
  - Catalog and meta IDs use the IMDb ID when present and fall back to `tmdb:<id>` for TMDB-only titles
  - The `meta` resource is advertised as a fallback, so clients do not report not-found errors for titles outside the local library

## [0.6.2]

- Update Cargo dependencies:
  - `axum` 0.7 -> 0.8 and `tower-http` 0.5 -> 0.7
  - `reqwest` 0.11 -> 0.13 (enable the `query` feature)
  - `notify` 6.1 -> 9.0
  - `dashmap` 5.5 -> 6.2, `sha2` 0.10 -> 0.11
  - `askama` 0.15 -> 0.16, `base64` 0.21 -> 0.23
  - `thiserror` 1.0 -> 2.0, `httpmock` 0.7 -> 0.9
  - Routine updates to `tokio`, `tokio-util`, `serde`, `serde_json`, `regex`, `lazy_static`, `walkdir`, `moka`, `anyhow`, `tracing-subscriber`, and `tempfile`
- Update GitHub Actions used by the CI and Docker build workflows:
  - `docker/login-action` 4.6.0 -> 4.8.0
  - `actions/upload-artifact` 7.0.1 -> 7.0.2
  - `actions/download-artifact` 8.0.1 -> 8.0.2
  - `Swatinem/rust-cache` 2.9.2 -> 2.9.3
- Fix the file watcher no longer matching canonical paths on delete, which left removed files in the catalog
- Fix the Docker image being built against Debian 13 (glibc 2.41) while running on Debian 12 (glibc 2.36), which failed at startup with a missing `GLIBC_2.38` symbol

## [0.6.1]

- Add dependabot for github actions and cargo

## [0.6.0]

- Add an opt-in catalog for video files that have no TMDB match, such as `.ts` sports recordings
  - Enable with `UNMATCHED_CATALOG=true`; it is disabled by default and appears as a separate "Unmatched Files on Local Network" catalog
  - Only known video files are listed, newest first, using the filename as the title
  - Selecting a file plays it directly without transcoding
  - A JPG, PNG, or WEBP beside a recording with the same basename is used as its poster; there is no folder-level lookup
  - Unmatched files are logged once, as a notice instead of warnings when the catalog is enabled, and counted as unmatched rather than failed in the scan summary
  - Matched movies and series are unchanged, and a file that later matches is removed from the unmatched catalog

## [0.5.9]

- Remove dependabot

## [0.5.8]

- Fix video links whose base64 path contained a `+`, which was read back as a space and rejected; links now use URL-safe base64
- Answer out-of-range requests with `416 Range Not Satisfiable` instead of `400`, and support suffix ranges (`bytes=-N`)
- Set `behaviorHints.notWebReady` on streams, as Stremio requires for plain-http and non-MP4 URLs
- Log each video request's range and response at debug level, along with how many bytes were sent before the connection closed

## [0.5.7]

- Support season folders in a series directory (`Show Name (2005)/Season 01/`)
  - The show name, year, and IMDb ID come from the show folder above the season folder
  - Recognises `Season 01`, `S01`, `Saison`, `Staffel`, and `Temporada`; `Specials` and `Extras` are season 0
  - Disc folders inside a season (`Season 01/Disc 1/`) are folded in, and a file with no `SxxEyy` is now an episode rather than a movie named after the season folder
  - The number is read from either end of the filename, including bracketed and past release tags, so `S01/Pilot (01) 1080p.mkv` and `Season 01/01 - Pilot.mkv` both resolve
  - A season folder needs a show folder above it, or there is no show name to match against TMDB
- Fix the pull request image deletion

## [0.5.6]

- Build a Docker image for every pull request, tagged with the branch name and the pull request number
- Remove the pull request image from the registry when the pull request is merged or closed
- Fix movies with a numeric title (`2012`, `1917`) never being indexed
- Honour an IMDb ID in the filename when the title cannot be parsed, and strip it from the parsed title
- Select TMDB search results by release year instead of the top-ranked hit, so remakes and newer entries no longer shadow the copy on disk
  - The year is now also read from a series folder name (`Show Name (2005)`) when the episode filename doesn't carry one

## [0.5.5]

- Update GitHub Actions used by the CI and Docker build workflows:
  - `actions/checkout` 4.4.0 -> 7.0.1
  - `actions/upload-artifact` 4.6.2 -> 7.0.1
  - `docker/build-push-action` 6.19.2 -> 7.4.0
  - `docker/setup-buildx-action` 3.12.0 -> 4.4.1
  - `docker/setup-qemu-action` 3.7.0 -> 4.4.0

## [0.5.4]

- Update GitHub Actions used by the Docker build workflow:
  - `actions/cache` 4.3.0 -> 6.1.0
  - `actions/download-artifact` 4.3.0 -> 8.0.1
  - `docker/login-action` 3.7.0 -> 4.6.0
  - `docker/metadata-action` 5.10.0 -> 6.2.0
  - `reproducible-containers/buildkit-cache-dance` 3.3.2 -> 3.4.0

## [0.5.3]

- Speed up Docker image builds with persistent BuildKit and Cargo build caches
- Pin GitHub Actions to commit SHAs and add weekly Dependabot updates

## [0.5.2]

- Add manual workflow dispatch for test Docker image builds

## [0.5.1]

- Add `linux/arm/v7` Docker image support for 32-bit Raspberry Pi OS

## [0.5.0]

- Catalog entries now use the TMDB title for the display name (falling back to the parsed filename)
- Add richer metadata to catalog entries from the existing TMDB lookups (no extra requests):
  - `releaseInfo` (release year) and `description` (overview)
  - `appExtras.ratings.tmdb` with TMDB rating and vote count
  - `posterShape: "poster"` on each entry
- Bump Rust MSRV-compatible TMDB metadata so file years no longer affect release year when TMDB data is present

## [0.4.0]

- Add optional `SCAN_CRON` config to run a full media library rescan on a schedule
  - Supports standard 5-field cron plus 6- and 7-field forms with seconds
- Add `POST /rescan` endpoint for Sonarr/Radarr webhooks
  - Requests arriving while a scan is in progress are queued and run when the current scan finishes
- Refactor automated integration tests into a shared helper module with focused per-feature suites

## [0.3.0]

- Add optional config override for poster URL

## [0.2.2]

- Changed automated integration tests to be more black-box

## [0.2.1]

- Add automated integration tests

## [0.2.0]

- Add authentication
  - To enable authentication, set a `PASSWORD` environment variable

## [0.1.4]

- Fix TMDB API Rate Limiter

## [0.1.3]

- Add Wiki

## [0.1.2]

- Tag and build containers on push to main

## [0.1.1]

- Version check for Pull Requests
- Cargo test & clippy for Pull Requests
- Tag generator when merged into main

## [0.1.0]

- Lanio initial version
- Scan library files
- Serve Stremio endpoints
- Add catalogs for media
