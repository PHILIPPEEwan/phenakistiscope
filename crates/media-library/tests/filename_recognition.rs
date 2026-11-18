use media_library::filename::{Recognition, recognize};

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

fn assert_all(cases: &[(&str, Recognition)]) {
    for (file_name, expected) in cases {
        assert_eq!(&recognize(file_name), expected, "file name: {file_name:?}");
    }
}

#[test]
fn recognizes_movies_with_a_year() {
    assert_all(&[
        (
            "Big.Buck.Bunny.2008.1080p.mkv",
            movie("Big Buck Bunny", Some(2008)),
        ),
        ("Sintel (2010).mp4", movie("Sintel", Some(2010))),
        (
            "Agent 327 (2017) [1080p].mkv",
            movie("Agent 327", Some(2017)),
        ),
        (
            "[BlenderStudio] Spring (2019).mkv",
            movie("Spring", Some(2019)),
        ),
        (
            "Cosmos.Laundromat.2015.1920x1080.webm",
            movie("Cosmos Laundromat", Some(2015)),
        ),
    ]);
}

#[test]
fn keeps_a_leading_number_in_the_title() {
    assert_all(&[
        (
            "2001.A.Space.Odyssey.1968.mkv",
            movie("2001 A Space Odyssey", Some(1968)),
        ),
        ("1917 (2019).mkv", movie("1917", Some(2019))),
        ("1917.mkv", movie("1917", None)),
    ]);
}

#[test]
fn recognizes_movies_without_a_year() {
    assert_all(&[
        ("Tears of Steel.mkv", movie("Tears of Steel", None)),
        (
            "elephants_dream_1080p_x264.mp4",
            movie("elephants dream", None),
        ),
    ]);
}

#[test]
fn only_strips_known_video_extensions() {
    assert_all(&[("Big.Buck.Bunny.2008", movie("Big Buck Bunny", Some(2008)))]);
}

#[test]
fn recognizes_episodes() {
    assert_all(&[
        ("Pioneer.One.S01E02.720p.mkv", episode("Pioneer One", 1, 2)),
        ("pioneer one 1x03.avi", episode("pioneer one", 1, 3)),
        ("Show_Name_-_s02e10.webm", episode("Show Name", 2, 10)),
        ("Show Name - S1 E5 - Pilot.mkv", episode("Show Name", 1, 5)),
        ("The.Show.S01E02E03.mkv", episode("The Show", 1, 2)),
    ]);
}

#[test]
fn rejects_names_without_a_title() {
    assert_all(&[
        ("", Recognition::Unrecognized),
        (".mkv", Recognition::Unrecognized),
        ("1080p.mkv", Recognition::Unrecognized),
        ("S01E01.mkv", Recognition::Unrecognized),
    ]);
}
