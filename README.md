# Lanio

An add-on for Stremio (or Stremio-like apps like Nuvio) that serves your local media files as streams over your Local Area Network (LAN). Point it at a directory of movies and TV shows, and they'll appear as stream options inside Stremio alongside any other sources you use.

Built with Rust to be hyper efficient with a low footprint on your server!

## Project State

I consider this project feature-complete. If you have any bugs or feature requests, please submit an issue and I'd be happy to work on them! Or feel free to fork! This project will always remain free and open sourced under the MIT License.

In video streaming apps, features such as [Jellyfin server support](https://nuviosync.com/blog/jellyfin-nuvio-setup) have arguably made this project obsolete. However, this is much more lightweight than a Jellyfin server, so it still serves a purpose in that regard, and I will continue maintaining it.

## How it works

On startup the server scans your media directory, parses filenames to extract title/year/episode info, and looks each one up via the TMDB API to get its IMDb ID. Stremio identifies content by IMDb ID, so once a file is matched it shows up as a stream option whenever you open that movie or episode.

After this initial scan, a file watcher watches the directory for any changes and makes adjustments in real time.

## Deployment and Installation

Please see [the wiki](https://github.com/Legume0704/lanio/wiki) for guides on deployment and installation, along with other helpful pages!

## License

MIT
