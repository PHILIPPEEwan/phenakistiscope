# Performance

How fast the library scans, measured as the brief requires: the time to scan a library of 1,000 files.

## Scan of a 1,000-file library

| Scan | Median | Fastest | Slowest |
| --- | --- | --- | --- |
| First scan of 1,000 files, into an empty library | 26 ms | 24 ms | 31 ms |
| Second scan, nothing changed | 2 ms | 2 ms | 2 ms |
| Scan after 10 files were added, 10 changed and 10 removed | 3 ms | 3 ms | 3 ms |

Measured on 2026-12-14, 5 runs each, on a laptop with an Intel Core i5-13420H (12 threads), an NVMe SSD with ext4, and Ubuntu 26.04.

### What was measured

The benchmark builds this library in a temporary folder:

- 400 films, such as `Film Number 12 (1962).mkv`
- 10 series of 3 seasons of 10 episodes, such as `Show 3/Season 2/Show.3.S02E07.1080p.mkv`
- 30 albums of 10 tracks, with MP3, FLAC and Ogg files: most with real tags, a quarter without tags

The time covers what a scan does: listing the folders, recognizing each file from its name or its tags, and writing the library to its SQLite database on disk.

It doesn't cover:

- **Fetching metadata.** It depends on the network and on the APIs' limits, not on the scan: MusicBrainz allows one request per second, so 100 albums take about 2 minutes. It runs on its own thread after the scan, and the library is usable meanwhile.
- **A cold disk cache.** The files were just written, so the system had them in memory. A first scan after a reboot, or on a slow hard disk, takes longer.
- **Network shares.** Listing an SMB share is slower than a local disk. The incremental scan helps most there: an unchanged file costs one comparison of its size and date.

### What it shows

- A first scan is quick enough that the user doesn't wait: the interface shows the library as it fills.
- After that, a scan only processes what changed, as the brief requires: with nothing to do, it takes a tenth of the first scan.

## Measuring again

```sh
make bench
```

It builds the library under `target/`, runs each scan 5 times, then prints the table above and the machine it ran on. The code is in [`scan_benchmark.rs`](../../crates/media-library/examples/scan_benchmark.rs).
