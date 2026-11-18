//! Playback through libmpv: commands, and the status the UI displays.

use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv, mpv_end_file_reason, mpv_error};

const OBSERVED_PROPERTIES: [(&str, Format); 4] = [
    ("media-title", Format::String),
    ("time-pos", Format::Double),
    ("duration", Format::Double),
    ("pause", Format::Flag),
];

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

    pub fn load(&self, media: &str) -> libmpv2::Result<()> {
        self.mpv.command("loadfile", &[media, "replace"])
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

    /// Applies every pending mpv event to `status`, and says whether playback
    /// has ended.
    pub fn process_events(&self, status: &mut PlaybackStatus) -> Option<PlaybackEnd> {
        while let Some(event) = self.mpv.wait_event(0.0) {
            match event {
                Ok(Event::PropertyChange { name, change, .. }) => status.apply(name, change),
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEnd {
    Finished,
    Failed,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct PlaybackStatus {
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
}

impl PlaybackStatus {
    fn apply(&mut self, property: &str, value: PropertyData<'_>) {
        match (property, value) {
            ("media-title", PropertyData::Str(title)) => title.clone_into(&mut self.title),
            ("time-pos", PropertyData::Double(position)) => self.position = position,
            ("duration", PropertyData::Double(duration)) => self.duration = duration,
            ("pause", PropertyData::Flag(paused)) => self.paused = paused,
            _ => {}
        }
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

fn format_time(seconds: f64) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        assert_eq!(status.summary(), "Paused · Sintel · 0:12 / 14:48");
    }
}
