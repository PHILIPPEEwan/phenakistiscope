//! The demo library's file names are deliberately hard. This checks that the
//! parser reads each of them as expected, and that no name in
//! `demo/library.toml` is left untested.

use media_library::filename::{Recognition, candidates};

const DEMO_LIBRARY: &str = include_str!("../../../demo/library.toml");

fn movie(title: &str, year: Option<u16>) -> Recognition {
    Recognition::Movie {
        title: title.to_owned(),
        year,
    }
}

fn episode(show: &str, season: u32, episode: u32) -> Recognition {
    Recognition::Episode {
        show: show.to_owned(),
        season,
        episode,
    }
}

/// Every video file of the demo library, and what the parser should read in
/// its name, the most likely reading first.
fn expected() -> Vec<(&'static str, Vec<Recognition>)> {
    vec![
        (
            "Films/big_buck_bunny_720p_surround.avi",
            vec![movie("big buck bunny", None)],
        ),
        // Glued into one word: the user corrects it by hand.
        (
            "Films/elephantsdream-480-h264-st-aac.mov",
            vec![movie("elephantsdream", None)],
        ),
        (
            "Films/Sintel.2010.2048.stereo.mp4",
            vec![movie("Sintel", Some(2010))],
        ),
        (
            "Films/tears_of_steel_720p.mov",
            vec![movie("tears of steel", None)],
        ),
        (
            "Films/Cosmos Laundromat - First Cycle (1080p).mp4",
            vec![movie("Cosmos Laundromat - First Cycle", None)],
        ),
        (
            "Films/02_gran_dillama_1080p.mp4",
            vec![movie("gran dillama", None), movie("02 gran dillama", None)],
        ),
        (
            "Series/Pioneer One/Pioneer.One.S01E01.720p.x264-VODO.mp4",
            vec![episode("Pioneer One", 1, 1)],
        ),
        (
            "Series/Pioneer One/pioneer one 1x02.mp4",
            vec![episode("pioneer one", 1, 2)],
        ),
        (
            "Series/Pioneer One/Pioneer One - 103 - Alone in the Night.mp4",
            vec![
                episode("Pioneer One", 1, 3),
                movie("Pioneer One - 103 - Alone in the Night", None),
            ],
        ),
    ]
}

/// The `save_as` of every film and episode in `demo/library.toml`.
fn demo_video_files() -> Vec<&'static str> {
    DEMO_LIBRARY
        .lines()
        .filter_map(|line| line.strip_prefix("save_as = \""))
        .filter_map(|value| value.strip_suffix('"'))
        .filter(|path| path.starts_with("Films/") || path.starts_with("Series/"))
        .collect()
}

#[test]
fn reads_every_demo_file_name_as_expected() {
    for (path, readings) in expected() {
        let file_name = path.rsplit('/').next().unwrap();
        assert_eq!(candidates(file_name), readings, "file name: {file_name:?}");
    }
}

#[test]
fn every_demo_video_file_is_tested() {
    let tested: Vec<_> = expected().into_iter().map(|(path, _)| path).collect();
    assert_eq!(demo_video_files(), tested);
}
