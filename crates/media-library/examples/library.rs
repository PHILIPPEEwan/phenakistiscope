//! Tries the media library from a terminal, without the TV interface.
//!
//! ```sh
//! cargo run -p media-library --example library -- add ~/Videos
//! cargo run -p media-library --example library -- add-share smb://nas/media user password
//! cargo run -p media-library --example library -- scan
//! cargo run -p media-library --example library -- fetch
//! cargo run -p media-library --example library -- list
//! ```
//!
//! The library is stored in `target/library/library.sqlite3`, or in the file
//! named by `LIBRARY`, and its images in an `images` folder next to it.
//! `fetch` reads the TMDB token from `TMDB_API_TOKEN`, or else from `.env`.

use anyhow::{Context, bail};
use media_library::{ImageCache, Library, MetadataSources, MusicBrainz, Shares, Tmdb};
use std::path::{Path, PathBuf};

fn main() -> anyhow::Result<()> {
    env_logger::init();
    let database = std::env::var_os("LIBRARY").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/library/library.sqlite3"),
        PathBuf::from,
    );
    let mut library =
        Library::open(&database).with_context(|| format!("opening {}", database.display()))?;
    library.use_shares(Shares::system());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["add", folder] => {
            let source = library.add_local_source(Path::new(folder))?;
            println!("Added {} ({}).", source.name, source.location);
        }
        ["add-share", address, username, password] => {
            let source = library.add_smb_source(address, username, password)?;
            println!("Added {} ({}).", source.name, source.location);
        }
        ["scan"] => {
            for source in library.sources()? {
                let report = library.scan_source(source.id, &mut |_| {})?;
                println!(
                    "{}: {:?}, {} files, {} added, {} changed, {} missing, {} removed",
                    source.name,
                    report.status,
                    report.found,
                    report.added,
                    report.changed,
                    report.marked_missing,
                    report.removed
                );
                for problem in report.problems {
                    println!("  {problem}");
                }
            }
        }
        ["fetch"] => {
            let tmdb = tmdb_token().map(|token| Tmdb::new(token, "en-US"));
            if tmdb.is_none() {
                eprintln!(
                    "No TMDB token in TMDB_API_TOKEN or in .env: films and series are skipped."
                );
            }
            let sources = MetadataSources {
                tmdb,
                musicbrainz: Some(MusicBrainz::new()),
                images: Some(ImageCache::new(image_folder(&database))),
            };
            let report = library.fetch_metadata(&sources, &mut |progress| {
                eprint!("\r{}/{}", progress.done, progress.total);
            })?;
            eprintln!();
            println!(
                "{} fetched, {} not found, {} expired, {} images downloaded, {} missing, {} removed",
                report.fetched,
                report.not_found,
                report.expired,
                report.images_downloaded,
                report.images_missing,
                report.images_removed
            );
            for problem in report.problems {
                println!("{problem}");
            }
        }
        ["list"] => list(&library, &ImageCache::new(image_folder(&database)))?,
        _ => bail!(
            "usage: library add <folder> | add-share <address> <user> <password> | scan | fetch | list"
        ),
    }
    Ok(())
}

/// The TMDB token: from `TMDB_API_TOKEN`, or else from `.env` in the current
/// folder, as `.env.example` explains.
fn tmdb_token() -> Option<String> {
    std::env::var("TMDB_API_TOKEN")
        .ok()
        .or_else(|| {
            std::fs::read_to_string(".env")
                .ok()?
                .lines()
                .find_map(|line| line.trim().strip_prefix("TMDB_API_TOKEN="))
                .map(|token| token.trim().to_owned())
        })
        .filter(|token| !token.is_empty())
}

/// The images are cached in an `images` folder next to the library.
fn image_folder(database: &Path) -> PathBuf {
    database.with_file_name("images")
}

fn list(library: &Library, images: &ImageCache) -> anyhow::Result<()> {
    println!("Films");
    for movie in library.movies()? {
        let year = movie
            .year
            .map(|year| format!(" ({year})"))
            .unwrap_or_default();
        let missing = if movie.missing { ", missing" } else { "" };
        println!("  {}{year}{missing}", movie.title);
        if let Some(poster) = movie.poster_url {
            match images.cached(&poster) {
                Some(file) => println!("    poster: {}", file.display()),
                None => println!("    poster: {poster} (not downloaded)"),
            }
        }
    }
    println!("Series");
    for series in library.series()? {
        println!("  {} ({} episodes)", series.name, series.episode_count);
        for season in library.seasons(series.id)? {
            for episode in library.episodes(season.id)? {
                println!(
                    "    S{:02}E{:02} {}",
                    episode.season_number,
                    episode.number,
                    episode.title.unwrap_or_default()
                );
            }
        }
    }
    println!("Albums");
    for album in library.albums()? {
        println!(
            "  {}, {} ({} tracks)",
            album.artist_name, album.title, album.track_count
        );
        for track in library.tracks(album.id)? {
            let number = track
                .number
                .map(|number| format!("{number:02} "))
                .unwrap_or_default();
            println!("    {number}{}", track.title);
        }
    }
    Ok(())
}
