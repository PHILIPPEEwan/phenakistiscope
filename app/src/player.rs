//! Playback through libmpv: commands, and the status the UI displays.

use crate::tracks::{SubtitleAdjustments, Track, TrackKind, Tracks};
use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv, mpv_end_file_reason, mpv_error};

const OBSERVED_PROPERTIES: [(&str, Format); 9] = [
    ("media-title", Format::String),
    ("time-pos", Format::Double),
    ("duration", Format::Double),
    ("pause", Format::Flag),
    ("sub-scale", Format::Double),
    ("sub-delay", Format::Double),
    // libmpv2 cannot read the track-list node itself. These change whenever a
    // track is added or selected, and the list is then read field by field.
    ("track-list/count", Format::Int64),
    ("current-tracks/audio/id", Format::Int64),
    ("current-tracks/sub/id", Format::Int64),
];

/// Folders next to the video where subtitle files are often kept.
const SUBTITLE_FOLDERS: &str = "subs:Subs:subtitles:Subtitles";

/// mpv measures subtitle margins on a 720-pixel-high screen, whatever the
/// window size.
const SUBTITLE_SCREEN_HEIGHT: f64 = 720.0;
/// mpv's default margin, kept as a gap above whatever covers the video.
const SUBTITLE_GAP: f64 = 22.0;
/// The largest margin mpv accepts.
const SUBTITLE_MAX_MARGIN: f64 = 300.0;

pub struct Player {
    mpv: Mpv,
}

/// Resolves once mpv has events waiting; call [`Player::process_events`] then.
pub type EventsReady = async_channel::Receiver<()>;

impl Player {
    /// The player lives for the whole process: video render contexts borrow it
    /// for as long as they exist, so it is never freed.
    ///
    /// Must be called on the main thread, after GTK has started.
    pub fn new() -> libmpv2::Result<(&'static Self, EventsReady)> {
        // libmpv refuses to start unless numbers are formatted the C way, but GTK
        // applies the user's locale at startup (a French locale writes 0,5 for 0.5).
        // SAFETY: called on the main thread before mpv starts its own threads, so
        // nothing reads the locale concurrently.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        let mut mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("hwdec", "auto-safe")?;
            // Without GPU drivers, slow software rendering beats a black screen;
            // mpv still warns about it in the log.
            init.set_option("gpu-sw", true)?;
            init.set_option("osc", false)?;
            init.set_option("input-default-bindings", false)?;
            init.set_option("ytdl", false)?;
            init.set_option("terminal", true)?;
            init.set_option("input-terminal", false)?;
            init.set_option("msg-level", "all=warn")?;
            // Load every subtitle file whose name contains the video's name, such
            // as "Film.en.srt" or "Film - French.srt", also from SUBTITLE_FOLDERS.
            init.set_option("sub-auto", "fuzzy")?;
            init.set_option("sub-file-paths", SUBTITLE_FOLDERS)?;
            Ok(())
        })?;
        mpv.disable_deprecated_events()?;
        for (name, format) in OBSERVED_PROPERTIES {
            mpv.observe_property(name, format, 0)?;
        }

        let (wakeups, events_ready) = async_channel::bounded(1);
        mpv.set_wakeup_callback(move || {
            // A full channel already holds a wakeup, and one wakeup drains every
            // queued event.
            let _ = wakeups.try_send(());
        });

        Ok((Box::leak(Box::new(Self { mpv })), events_ready))
    }

    pub fn mpv(&self) -> &Mpv {
        &self.mpv
    }

    /// Plays `media`, from `start` seconds in, or from the beginning.
    pub fn load(&self, media: &str, start: Option<f64>) -> libmpv2::Result<()> {
        // mpv keeps the pause state from one file to the next.
        self.mpv.set_property("pause", false)?;
        match start {
            // A per-file option, so the next file starts from its beginning.
            // The -1 is the playlist index argument, needed before options
            // since mpv 0.38.
            Some(start) => self.mpv.command(
                "loadfile",
                &[media, "replace", "-1", &format!("start={start}")],
            ),
            None => self.mpv.command("loadfile", &[media, "replace"]),
        }
    }

    pub fn stop(&self) -> libmpv2::Result<()> {
        self.mpv.command("stop", &[])
    }

    pub fn toggle_pause(&self) -> libmpv2::Result<()> {
        self.mpv.command("cycle", &["pause"])
    }

    pub fn seek(&self, seconds: f64) -> libmpv2::Result<()> {
        self.mpv
            .command("seek", &[&seconds.to_string(), "relative"])
    }

    /// Plays the track `id` of this kind, or turns the kind off with `None`.
    pub fn select_track(&self, kind: TrackKind, id: Option<i64>) -> libmpv2::Result<()> {
        let value = id.map_or_else(|| "no".to_owned(), |id| id.to_string());
        self.mpv.set_property(kind.mpv_property(), value)
    }

    /// `scale` is a factor of the normal size: 1.0 is the normal size.
    pub fn set_subtitle_scale(&self, scale: f64) -> libmpv2::Result<()> {
        self.mpv.set_property("sub-scale", scale)
    }

    /// Positive delays show subtitles later.
    pub fn set_subtitle_delay(&self, seconds: f64) -> libmpv2::Result<()> {
        self.mpv.set_property("sub-delay", seconds)
    }

    /// Keeps text subtitles above the bottom `covered` share of the video
    /// (0.0 to 1.0), where the interface draws over it.
    pub fn keep_subtitles_above(&self, covered: f64) -> libmpv2::Result<()> {
        self.mpv
            .set_property("sub-margin-y", subtitle_margin(covered))
    }

    /// Applies every pending mpv event to `status`, and says whether playback
    /// has ended.
    pub fn process_events(&self, status: &mut PlaybackStatus) -> Option<PlaybackEnd> {
        let mut tracks_changed = false;
        let end = self.drain_events(status, &mut tracks_changed);
        // Once per batch: reading the list costs a dozen property reads a track.
        if tracks_changed {
            status.tracks = self.read_tracks();
        }
        end
    }

    fn drain_events(
        &self,
        status: &mut PlaybackStatus,
        tracks_changed: &mut bool,
    ) -> Option<PlaybackEnd> {
        while let Some(event) = self.mpv.wait_event(0.0) {
            match event {
                Ok(Event::PropertyChange { name, change, .. }) => {
                    *tracks_changed |= status.apply(name, change);
                }
                Ok(Event::FileLoaded) => {
                    status.file_loaded();
                    *tracks_changed = true;
                }
                Ok(Event::EndFile(mpv_end_file_reason::Eof | mpv_end_file_reason::Quit))
                | Ok(Event::Shutdown) => return Some(PlaybackEnd::Finished),
                Ok(_) => {}
                // libmpv2 reports a file that failed to play as an error on the
                // end-file event rather than as EndFile(Error).
                Err(libmpv2::Error::Raw(
                    code @ (mpv_error::LoadingFailed
                    | mpv_error::NothingToPlay
                    | mpv_error::UnknownFormat),
                )) => {
                    log::error!("mpv could not play the media (mpv error {code})");
                    return Some(PlaybackEnd::Failed);
                }
                Err(error) => log::warn!("mpv event error: {error}"),
            }
        }
        None
    }

    fn read_tracks(&self) -> Tracks {
        let mut tracks = Tracks::default();
        let count = self
            .mpv
            .get_property::<i64>("track-list/count")
            .unwrap_or(0);
        for index in 0..count {
            let field = |name: &str| format!("track-list/{index}/{name}");
            let text = |name| {
                self.mpv
                    .get_property::<String>(&field(name))
                    .ok()
                    .filter(|value| !value.is_empty())
            };
            let flag = |name| self.mpv.get_property::<bool>(&field(name)).unwrap_or(false);

            let Some(kind) = text("type").as_deref().and_then(TrackKind::from_mpv) else {
                continue;
            };
            let Ok(id) = self.mpv.get_property::<i64>(&field("id")) else {
                continue;
            };
            tracks.push(
                kind,
                Track {
                    id,
                    title: text("title"),
                    language: text("lang"),
                    codec: text("codec"),
                    channels: self.mpv.get_property(&field("demux-channel-count")).ok(),
                    external_file: text("external-filename"),
                    forced: flag("forced"),
                    hearing_impaired: flag("hearing-impaired"),
                    visual_impaired: flag("visual-impaired"),
                    selected: flag("selected"),
                },
            );
        }
        tracks
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEnd {
    Finished,
    Failed,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct PlaybackStatus {
    pub title: String,
    /// In seconds; NaN until mpv reports it for the file playing.
    pub position: f64,
    /// In seconds; 0 while unknown.
    pub duration: f64,
    /// Whether mpv has opened the file loaded last. Until then, positions
    /// and ends belong to the file before.
    pub loaded: bool,
    pub paused: bool,
    pub tracks: Tracks,
    pub subtitles: SubtitleAdjustments,
}

impl PlaybackStatus {
    /// mpv opened a new file: what it reported before was about the previous
    /// one.
    fn file_loaded(&mut self) {
        self.loaded = true;
        self.position = f64::NAN;
        self.duration = 0.0;
    }

    /// Records a property change. Returns whether the track list must be read
    /// again, which the caller does once for a whole batch of events.
    fn apply(&mut self, property: &str, value: PropertyData<'_>) -> bool {
        match (property, value) {
            ("media-title", PropertyData::Str(title)) => title.clone_into(&mut self.title),
            ("time-pos", PropertyData::Double(position)) => self.position = position,
            ("duration", PropertyData::Double(duration)) => self.duration = duration,
            ("pause", PropertyData::Flag(paused)) => self.paused = paused,
            ("sub-scale", PropertyData::Double(scale)) => self.subtitles.scale = scale,
            ("sub-delay", PropertyData::Double(delay)) => self.subtitles.delay = delay,
            ("track-list/count" | "current-tracks/audio/id" | "current-tracks/sub/id", _) => {
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn summary(&self) -> String {
        let state = if self.paused { "Paused" } else { "Playing" };
        format!(
            "{state} · {} · {} / {}",
            self.title,
            format_time(self.position),
            format_time(self.duration)
        )
    }
}

/// "1:15", or "1:02:05" past an hour.
pub fn format_time(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds as u64
    } else {
        0
    };
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The `sub-margin-y` that clears the bottom `covered` share of the video.
fn subtitle_margin(covered: f64) -> i64 {
    let margin = covered.clamp(0.0, 1.0) * SUBTITLE_SCREEN_HEIGHT + SUBTITLE_GAP;
    // Within 0..=300, so the conversion is exact.
    margin.round().min(SUBTITLE_MAX_MARGIN) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifts_subtitles_above_what_covers_the_video() {
        assert_eq!(subtitle_margin(0.0), 22);
        // A bar covering the bottom sixth of the picture.
        assert_eq!(subtitle_margin(1.0 / 6.0), 142);
        assert_eq!(subtitle_margin(0.9), 300);
        assert_eq!(subtitle_margin(-1.0), 22);
    }

    #[test]
    fn formats_times_like_a_player() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(75.9), "1:15");
        assert_eq!(format_time(3725.0), "1:02:05");
    }

    #[test]
    fn treats_unknown_times_as_zero() {
        assert_eq!(format_time(-3.0), "0:00");
        assert_eq!(format_time(f64::NAN), "0:00");
    }

    #[test]
    fn summary_says_the_state_in_words() {
        let status = PlaybackStatus {
            title: "Sintel".to_owned(),
            position: 12.0,
            duration: 888.0,
            paused: true,
            ..PlaybackStatus::default()
        };
        assert_eq!(status.summary(), "Paused · Sintel · 0:12 / 14:48");
    }

    #[test]
    fn asks_for_the_track_list_only_when_tracks_change() {
        let mut status = PlaybackStatus::default();
        assert!(!status.apply("time-pos", PropertyData::Double(3.0)));
        assert!(status.apply("track-list/count", PropertyData::Int64(4)));
        // A kind turned off makes the property unavailable rather than 0.
        assert!(status.apply("current-tracks/sub/id", PropertyData::None));
    }

    #[test]
    fn forgets_the_previous_file_once_a_new_one_opens() {
        let mut status = PlaybackStatus::default();
        status.apply("time-pos", PropertyData::Double(1200.0));
        status.apply("duration", PropertyData::Double(1500.0));
        assert!(!status.loaded);

        status.file_loaded();
        assert!(status.loaded);
        assert!(status.position.is_nan());
        assert_eq!(status.duration, 0.0);

        status.apply("time-pos", PropertyData::Double(0.5));
        assert_eq!(status.position, 0.5);
    }

    #[test]
    fn records_subtitle_adjustments() {
        let mut status = PlaybackStatus::default();
        status.apply("sub-scale", PropertyData::Double(1.5));
        status.apply("sub-delay", PropertyData::Double(-0.4));
        assert_eq!(
            status.subtitles,
            SubtitleAdjustments {
                scale: 1.5,
                delay: -0.4
            }
        );
    }
}
