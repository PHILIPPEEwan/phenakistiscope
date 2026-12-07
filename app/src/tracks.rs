//! The audio and subtitle tracks of the media being played, how the interface
//! names them, and the subtitle adjustments. Pure logic, without mpv or GTK, so
//! that the TV interface and the phone remote describe tracks the same way.

use std::collections::HashMap;
use std::ops::RangeInclusive;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

impl TrackKind {
    /// Reads mpv's `track-list/N/type`. Video tracks are not offered to the
    /// user, so they have no kind here.
    pub fn from_mpv(name: &str) -> Option<Self> {
        match name {
            "audio" => Some(Self::Audio),
            "sub" => Some(Self::Subtitle),
            _ => None,
        }
    }

    /// The mpv property that selects a track of this kind.
    pub fn mpv_property(self) -> &'static str {
        match self {
            Self::Audio => "aid",
            Self::Subtitle => "sid",
        }
    }
}

/// One audio or subtitle track, as mpv describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    /// mpv's track ID, counted from 1 within each kind.
    pub id: i64,
    pub title: Option<String>,
    /// An ISO 639 code, possibly with a region, such as `en`, `fre` or `pt-BR`.
    pub language: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<i64>,
    /// The file the track was loaded from, for a track outside the media file,
    /// such as an `.srt` next to the video.
    pub external_file: Option<String>,
    pub forced: bool,
    pub hearing_impaired: bool,
    /// An audio description track.
    pub visual_impaired: bool,
    pub selected: bool,
}

impl Track {
    /// What the user reads: the language first, then what tells this track
    /// apart from the others, such as "English · 5.1 · AC-3".
    pub fn label(&self, kind: TrackKind) -> String {
        let language = self.language.as_deref().and_then(language_name);
        // A title that only repeats the language says nothing more.
        let title = self.title().filter(|title| {
            !title.is_empty()
                && ![language.as_deref(), self.language.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|language| title.eq_ignore_ascii_case(language))
        });

        let mut parts = Vec::new();
        match (language, title) {
            (Some(language), title) => {
                parts.push(language);
                parts.extend(title);
            }
            (None, Some(title)) => parts.push(title),
            (None, None) => parts.push(format!("Track {}", self.id)),
        }
        match kind {
            TrackKind::Audio => {
                parts.extend(self.channels.and_then(channel_layout));
                if self.visual_impaired {
                    parts.push("Audio description".to_owned());
                }
                parts.extend(
                    self.codec
                        .as_deref()
                        .and_then(audio_codec_name)
                        .map(str::to_owned),
                );
            }
            TrackKind::Subtitle => {
                if self.forced {
                    parts.push("Forced".to_owned());
                }
                if self.hearing_impaired {
                    parts.push("Hard of hearing".to_owned());
                }
            }
        }
        if self.external_file.is_some() {
            parts.push("External file".to_owned());
        }
        parts.join(" · ")
    }

    /// The track's title. mpv titles an external file that has none after the
    /// file name, minus the video's name: "Film.en.sdh.srt" gives "en.sdh.srt",
    /// and "Film - Spanish.srt" gives " - Spanish.srt". The extension, and the
    /// tags mpv already read into the language and flags, are dropped: what is
    /// left names the track, such as "Spanish", or nothing.
    fn title(&self) -> Option<String> {
        let title = self.title.as_deref()?.trim();
        let named_after_file = self
            .external_file
            .as_deref()
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .is_some_and(|file_name| file_name.ends_with(title));
        if !named_after_file {
            return Some(title.to_owned());
        }

        // mpv also removed the dot before the extension when nothing came
        // between the video's name and it.
        let stem = title.rsplit_once('.').map_or("", |(stem, _)| stem);
        let mut words: Vec<_> = stem.split('.').collect();
        while let Some(word) = words.last() {
            let is_tag = FILE_NAME_TAGS
                .iter()
                .any(|tag| word.eq_ignore_ascii_case(tag))
                || self
                    .language
                    .as_deref()
                    .is_some_and(|language| word.eq_ignore_ascii_case(language));
            if !is_tag {
                break;
            }
            words.pop();
        }
        Some(
            words
                .join(".")
                .trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.'))
                .to_owned(),
        )
    }
}

/// Tags that mpv reads from the end of a subtitle file's name into the track's
/// flags: "Film.en.sdh.srt" is hard of hearing.
const FILE_NAME_TAGS: [&str; 5] = ["sdh", "hi", "cc", "forced", "default"];

/// Every audio and subtitle track of the current media, in mpv's order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracks {
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

impl Tracks {
    pub fn of_kind(&self, kind: TrackKind) -> &[Track] {
        match kind {
            TrackKind::Audio => &self.audio,
            TrackKind::Subtitle => &self.subtitles,
        }
    }

    pub fn push(&mut self, kind: TrackKind, track: Track) {
        match kind {
            TrackKind::Audio => self.audio.push(track),
            TrackKind::Subtitle => self.subtitles.push(track),
        }
    }

    /// The ID of the track playing, or `None` when this kind is off.
    pub fn selected(&self, kind: TrackKind) -> Option<i64> {
        self.of_kind(kind)
            .iter()
            .find(|track| track.selected)
            .map(|track| track.id)
    }

    /// Each track's ID and label. Two tracks never share a label: when their
    /// descriptions are the same, their track numbers tell them apart.
    pub fn labels(&self, kind: TrackKind) -> Vec<(i64, String)> {
        let labels: Vec<_> = self
            .of_kind(kind)
            .iter()
            .map(|track| (track.id, track.label(kind)))
            .collect();
        let mut counts = HashMap::<&str, usize>::new();
        for (_, label) in &labels {
            *counts.entry(label).or_default() += 1;
        }
        labels
            .iter()
            .map(|(id, label)| {
                if counts[label.as_str()] > 1 {
                    (*id, format!("{label} · Track {id}"))
                } else {
                    (*id, label.clone())
                }
            })
            .collect()
    }
}

/// The English name of an ISO 639-1 or 639-2 language code, keeping a region
/// if there is one: `fre` gives "French", `pt-BR` gives "Portuguese (BR)".
/// Unknown codes are shown as they are; "undetermined" codes give `None`.
pub fn language_name(code: &str) -> Option<String> {
    let code = code.trim();
    let (base, region) = match code.split_once(['-', '_']) {
        Some((base, region)) => (base, Some(region)),
        None => (code, None),
    };
    let base = base.to_ascii_lowercase();
    if base.is_empty() || matches!(base.as_str(), "und" | "unk" | "mis" | "zxx") {
        return None;
    }
    let name = LANGUAGES
        .iter()
        .find(|(codes, _)| codes.contains(&base.as_str()))
        .map_or(code, |(_, name)| name);
    Some(match region {
        Some(region) if name != code => format!("{name} ({})", region.to_ascii_uppercase()),
        _ => name.to_owned(),
    })
}

/// Language codes: ISO 639-1, then the ISO 639-2 bibliographic and
/// terminology codes, which differ for some languages.
const LANGUAGES: &[(&[&str], &str)] = &[
    (&["ar", "ara"], "Arabic"),
    (&["bg", "bul"], "Bulgarian"),
    (&["br", "bre"], "Breton"),
    (&["ca", "cat"], "Catalan"),
    (&["cs", "cze", "ces"], "Czech"),
    (&["da", "dan"], "Danish"),
    (&["de", "ger", "deu"], "German"),
    (&["el", "gre", "ell"], "Greek"),
    (&["en", "eng"], "English"),
    (&["es", "spa"], "Spanish"),
    (&["eu", "baq", "eus"], "Basque"),
    (&["fa", "per", "fas"], "Persian"),
    (&["fi", "fin"], "Finnish"),
    (&["fr", "fre", "fra"], "French"),
    (&["he", "heb"], "Hebrew"),
    (&["hi", "hin"], "Hindi"),
    (&["hr", "hrv"], "Croatian"),
    (&["hu", "hun"], "Hungarian"),
    (&["id", "ind"], "Indonesian"),
    (&["is", "ice", "isl"], "Icelandic"),
    (&["it", "ita"], "Italian"),
    (&["ja", "jpn"], "Japanese"),
    (&["ko", "kor"], "Korean"),
    (&["la", "lat"], "Latin"),
    (&["ms", "may", "msa"], "Malay"),
    (&["nb", "nob", "no", "nor"], "Norwegian"),
    (&["nl", "dut", "nld"], "Dutch"),
    (&["pl", "pol"], "Polish"),
    (&["pt", "por"], "Portuguese"),
    (&["ro", "rum", "ron"], "Romanian"),
    (&["ru", "rus"], "Russian"),
    (&["sk", "slo", "slk"], "Slovak"),
    (&["sl", "slv"], "Slovenian"),
    (&["sr", "srp"], "Serbian"),
    (&["sv", "swe"], "Swedish"),
    (&["ta", "tam"], "Tamil"),
    (&["th", "tha"], "Thai"),
    (&["tr", "tur"], "Turkish"),
    (&["uk", "ukr"], "Ukrainian"),
    (&["vi", "vie"], "Vietnamese"),
    (&["zh", "chi", "zho"], "Chinese"),
];

fn channel_layout(channels: i64) -> Option<String> {
    match channels {
        ..=0 => None,
        1 => Some("Mono".to_owned()),
        2 => Some("Stereo".to_owned()),
        6 => Some("5.1".to_owned()),
        8 => Some("7.1".to_owned()),
        channels => Some(format!("{channels} channels")),
    }
}

/// The name people know an audio format by. Formats without a well-known name
/// are left out rather than shown as jargon.
fn audio_codec_name(codec: &str) -> Option<&'static str> {
    Some(match codec {
        "aac" => "AAC",
        "ac3" => "AC-3",
        "eac3" => "E-AC-3",
        "dts" => "DTS",
        "truehd" => "TrueHD",
        "mp3" => "MP3",
        "mp2" => "MP2",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "flac" => "FLAC",
        "alac" => "ALAC",
        codec if codec.starts_with("pcm_") => "PCM",
        _ => return None,
    })
}

/// Subtitle size and timing, which the user adjusts while watching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubtitleAdjustments {
    /// mpv's `sub-scale`: 1.0 is the normal size.
    pub scale: f64,
    /// mpv's `sub-delay`, in seconds: positive shows subtitles later.
    pub delay: f64,
}

impl Default for SubtitleAdjustments {
    fn default() -> Self {
        Self {
            scale: 1.0,
            delay: 0.0,
        }
    }
}

/// Subtitle size, in percent of the normal size, and its step.
pub const SUBTITLE_SCALE_PERCENT: RangeInclusive<f64> = 50.0..=200.0;
pub const SUBTITLE_SCALE_STEP: f64 = 10.0;
/// Subtitle delay, in seconds, and its step: fine enough to fix an `.srt`
/// made for another release of the film.
pub const SUBTITLE_DELAY_SECONDS: RangeInclusive<f64> = -10.0..=10.0;
pub const SUBTITLE_DELAY_STEP: f64 = 0.1;

pub fn format_subtitle_scale(percent: f64) -> String {
    format!("{} %", percent.round())
}

/// Shows the sign, so the user knows which way the subtitles moved.
pub fn format_subtitle_delay(seconds: f64) -> String {
    // Rounding first keeps -0.04 from showing as "-0.0 s".
    let tenths = (seconds * 10.0).round() / 10.0;
    if tenths == 0.0 {
        "0.0 s".to_owned()
    } else {
        format!("{tenths:+.1} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64) -> Track {
        Track {
            id,
            ..Track::default()
        }
    }

    #[test]
    fn names_languages_from_both_iso_639_code_sets() {
        assert_eq!(language_name("en").as_deref(), Some("English"));
        assert_eq!(language_name("fre").as_deref(), Some("French"));
        assert_eq!(language_name("fra").as_deref(), Some("French"));
        assert_eq!(language_name("GER").as_deref(), Some("German"));
    }

    #[test]
    fn keeps_the_region_of_a_language() {
        assert_eq!(language_name("pt-BR").as_deref(), Some("Portuguese (BR)"));
        assert_eq!(language_name("en_us").as_deref(), Some("English (US)"));
    }

    #[test]
    fn shows_unknown_codes_as_they_are_and_hides_undetermined_ones() {
        assert_eq!(language_name("tlh").as_deref(), Some("tlh"));
        assert_eq!(language_name("tlh-QO").as_deref(), Some("tlh-QO"));
        assert_eq!(language_name("und"), None);
        assert_eq!(language_name(""), None);
    }

    #[test]
    fn labels_an_audio_track_with_its_language_layout_and_format() {
        let english = Track {
            language: Some("eng".to_owned()),
            channels: Some(6),
            codec: Some("ac3".to_owned()),
            ..track(1)
        };
        assert_eq!(english.label(TrackKind::Audio), "English · 5.1 · AC-3");
    }

    #[test]
    fn keeps_a_title_that_says_more_than_the_language() {
        let commentary = Track {
            language: Some("en".to_owned()),
            title: Some("Director's commentary".to_owned()),
            channels: Some(2),
            ..track(2)
        };
        assert_eq!(
            commentary.label(TrackKind::Audio),
            "English · Director's commentary · Stereo"
        );

        let redundant = Track {
            language: Some("fr".to_owned()),
            title: Some("french".to_owned()),
            ..track(3)
        };
        assert_eq!(redundant.label(TrackKind::Audio), "French");
    }

    #[test]
    fn falls_back_to_the_title_then_the_track_number() {
        let titled = Track {
            title: Some("Original".to_owned()),
            ..track(1)
        };
        assert_eq!(titled.label(TrackKind::Audio), "Original");
        assert_eq!(track(4).label(TrackKind::Subtitle), "Track 4");
    }

    #[test]
    fn says_which_tracks_serve_accessibility() {
        let description = Track {
            language: Some("fr".to_owned()),
            visual_impaired: true,
            ..track(2)
        };
        assert_eq!(
            description.label(TrackKind::Audio),
            "French · Audio description"
        );

        let subtitles = Track {
            language: Some("en".to_owned()),
            hearing_impaired: true,
            external_file: Some("/films/Film.en.sdh.srt".to_owned()),
            title: Some("en.sdh.srt".to_owned()),
            ..track(1)
        };
        assert_eq!(
            subtitles.label(TrackKind::Subtitle),
            "English · Hard of hearing · External file"
        );
    }

    #[test]
    fn names_external_files_by_what_their_name_adds_to_the_video_name() {
        let external = |file: &str, title: &str, language: Option<&str>| Track {
            external_file: Some(format!("/films/Subs/{file}")),
            title: Some(title.to_owned()),
            language: language.map(str::to_owned),
            ..track(5)
        };
        // mpv found the language in the name, and the title only repeats it.
        assert_eq!(
            external("Film.it.srt", "it.srt", Some("it")).label(TrackKind::Subtitle),
            "Italian · External file"
        );
        assert_eq!(
            external("Film - Spanish.srt", " - Spanish.srt", None).label(TrackKind::Subtitle),
            "Spanish · External file"
        );
        // Named exactly like the video: nothing tells it apart but its number.
        assert_eq!(
            external("Film.srt", "srt", None).label(TrackKind::Subtitle),
            "Track 5 · External file"
        );
    }

    #[test]
    fn keeps_the_title_an_external_file_gives_itself() {
        let titled = Track {
            external_file: Some("/films/Film.ass".to_owned()),
            title: Some("Signs and songs".to_owned()),
            language: Some("en".to_owned()),
            ..track(2)
        };
        assert_eq!(
            titled.label(TrackKind::Subtitle),
            "English · Signs and songs · External file"
        );
    }

    #[test]
    fn marks_forced_subtitles() {
        let forced = Track {
            language: Some("en".to_owned()),
            forced: true,
            ..track(1)
        };
        assert_eq!(forced.label(TrackKind::Subtitle), "English · Forced");
    }

    #[test]
    fn leaves_out_audio_formats_without_a_well_known_name() {
        let unusual = Track {
            language: Some("en".to_owned()),
            codec: Some("wmav2".to_owned()),
            ..track(1)
        };
        assert_eq!(unusual.label(TrackKind::Audio), "English");
        assert_eq!(audio_codec_name("pcm_s16le"), Some("PCM"));
    }

    #[test]
    fn names_channel_layouts() {
        assert_eq!(channel_layout(1).as_deref(), Some("Mono"));
        assert_eq!(channel_layout(8).as_deref(), Some("7.1"));
        assert_eq!(channel_layout(3).as_deref(), Some("3 channels"));
        assert_eq!(channel_layout(0), None);
    }

    #[test]
    fn tells_identical_tracks_apart_by_number() {
        let english = |id| Track {
            language: Some("en".to_owned()),
            ..track(id)
        };
        let tracks = Tracks {
            subtitles: vec![
                english(1),
                english(2),
                Track {
                    language: Some("fr".to_owned()),
                    ..track(3)
                },
            ],
            ..Tracks::default()
        };
        assert_eq!(
            tracks.labels(TrackKind::Subtitle),
            [
                (1, "English · Track 1".to_owned()),
                (2, "English · Track 2".to_owned()),
                (3, "French".to_owned()),
            ]
        );
    }

    #[test]
    fn finds_the_selected_track_of_each_kind() {
        let mut tracks = Tracks::default();
        tracks.push(TrackKind::Audio, track(1));
        tracks.push(
            TrackKind::Audio,
            Track {
                selected: true,
                ..track(2)
            },
        );
        tracks.push(TrackKind::Subtitle, track(1));
        assert_eq!(tracks.selected(TrackKind::Audio), Some(2));
        assert_eq!(tracks.selected(TrackKind::Subtitle), None);
    }

    #[test]
    fn reads_mpv_track_types() {
        assert_eq!(TrackKind::from_mpv("audio"), Some(TrackKind::Audio));
        assert_eq!(TrackKind::from_mpv("sub"), Some(TrackKind::Subtitle));
        assert_eq!(TrackKind::from_mpv("video"), None);
        assert_eq!(TrackKind::Subtitle.mpv_property(), "sid");
    }

    #[test]
    fn formats_subtitle_adjustments() {
        assert_eq!(format_subtitle_scale(120.0), "120 %");
        assert_eq!(format_subtitle_delay(0.3), "+0.3 s");
        assert_eq!(format_subtitle_delay(-1.25), "-1.3 s");
        assert_eq!(format_subtitle_delay(-0.04), "0.0 s");
        assert_eq!(format_subtitle_delay(0.0), "0.0 s");
    }
}
