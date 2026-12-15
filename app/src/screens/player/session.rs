//! One media item's time in the player: where it started, when its position
//! is worth saving, and which episode comes after it. No GTK and no mpv, so
//! the rules are unit-tested.

use crate::media::Media;
use crate::player::PlaybackStatus;
use media_library::resume::{Decision, ResumePolicy, ResumeTracker};

pub struct Session {
    media: Media,
    /// Where playback starts, in seconds; `None` for the beginning.
    start: Option<f64>,
    tracker: ResumeTracker,
    was_paused: bool,
    /// The episode to offer when this one ends, once it has been looked for.
    next: Option<Media>,
}

impl Session {
    pub fn new(media: Media, start: Option<f64>, policy: ResumePolicy) -> Self {
        Self {
            media,
            start,
            tracker: ResumeTracker::new(policy, start.unwrap_or(0.0)),
            was_paused: false,
            next: None,
        }
    }

    pub fn media(&self) -> &Media {
        &self.media
    }

    pub fn start(&self) -> Option<f64> {
        self.start
    }

    pub fn next(&self) -> Option<&Media> {
        self.next.as_ref()
    }

    pub fn set_next(&mut self, next: Option<Media>) {
        self.next = next;
    }

    /// What to store after a batch of player events, if anything: every few
    /// seconds of playback, and as soon as playback pauses.
    pub fn observe(&mut self, status: &PlaybackStatus) -> Option<Decision> {
        let (position, duration) = playing_position(status)?;
        let paused_now = status.paused && !self.was_paused;
        self.was_paused = status.paused;
        if paused_now {
            Some(self.tracker.checkpoint(position, duration))
        } else {
            self.tracker.progress(position, duration)
        }
    }

    /// What to store when the user stops playback. `None` if the file never
    /// played, which leaves any earlier resume point as it was.
    pub fn stopped(&mut self, status: &PlaybackStatus) -> Option<Decision> {
        let (position, duration) = playing_position(status)?;
        Some(self.tracker.checkpoint(position, duration))
    }
}

/// The position and duration of the file mpv plays, once it has reported
/// them for this file rather than the one before.
fn playing_position(status: &PlaybackStatus) -> Option<(f64, Option<f64>)> {
    (status.loaded && status.position.is_finite()).then(|| {
        let duration = (status.duration > 0.0).then_some(status.duration);
        (status.position, duration)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_library::resume::ResumePoint;

    const LENGTH: f64 = 888.0;

    fn session(start: Option<f64>) -> Session {
        Session::new(
            Media::from_location("/videos/Sintel.2010.mkv"),
            start,
            ResumePolicy::default(),
        )
    }

    fn playing(position: f64) -> PlaybackStatus {
        PlaybackStatus {
            position,
            duration: LENGTH,
            loaded: true,
            ..PlaybackStatus::default()
        }
    }

    fn saved(position: f64) -> Option<Decision> {
        Some(Decision::Save(ResumePoint {
            position,
            duration: Some(LENGTH),
        }))
    }

    #[test]
    fn ignores_positions_from_the_file_before() {
        let mut session = session(None);
        let stale = PlaybackStatus {
            loaded: false,
            ..playing(1200.0)
        };
        assert_eq!(session.observe(&stale), None);
        assert_eq!(session.stopped(&stale), None);
    }

    #[test]
    fn ignores_the_time_before_mpv_reports_a_position() {
        let mut session = session(Some(395.0));
        assert_eq!(session.observe(&playing(f64::NAN)), None);
        assert_eq!(session.stopped(&playing(f64::NAN)), None);
    }

    #[test]
    fn saves_while_playing() {
        let mut session = session(None);
        assert_eq!(session.observe(&playing(5.0)), None);
        assert_eq!(session.observe(&playing(100.0)), saved(100.0));
    }

    #[test]
    fn saves_as_soon_as_playback_pauses() {
        let mut session = session(None);
        assert_eq!(session.observe(&playing(100.0)), saved(100.0));
        let paused = PlaybackStatus {
            paused: true,
            ..playing(103.0)
        };
        assert_eq!(session.observe(&paused), saved(103.0));
        // Still paused: nothing new to save.
        assert_eq!(session.observe(&paused), None);
    }

    #[test]
    fn saves_where_the_user_stopped() {
        let mut session = session(Some(395.0));
        assert_eq!(session.observe(&playing(397.0)), None);
        assert_eq!(session.stopped(&playing(398.0)), saved(398.0));
    }

    #[test]
    fn forgets_when_stopped_at_the_end() {
        let mut session = session(None);
        assert_eq!(
            session.stopped(&playing(LENGTH - 10.0)),
            Some(Decision::Forget)
        );
    }
}
