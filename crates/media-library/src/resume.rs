//! Resume points: where the user stopped watching a media item, and when that
//! is worth offering to resume.
//!
//! The rules are plain functions of the position and the duration, with no
//! player or storage behind them, so they are tested on their own. Storing the
//! points is the job of a [`PositionStore`](crate::positions::PositionStore).

/// Where playback stopped, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumePoint {
    pub position: f64,
    /// `None` when the length is unknown, as for some streams.
    pub duration: Option<f64>,
}

/// What to do with the resume point of a media item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decision {
    /// Remember this point.
    Save(ResumePoint),
    /// Nothing to resume: the user barely started, or reached the end.
    Forget,
}

/// When a position is worth resuming from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumePolicy {
    /// Below this position, in seconds, starting over loses nothing.
    pub min_position: f64,
    /// Within this share of the end (credits, mostly), the media counts as
    /// finished.
    pub end_share: f64,
    /// ... and never less than this many seconds before the end.
    pub min_end_margin: f64,
    /// How far before the saved point playback resumes, to pick up the thread.
    pub rewind: f64,
}

impl Default for ResumePolicy {
    fn default() -> Self {
        Self {
            min_position: 30.0,
            end_share: 0.05,
            min_end_margin: 30.0,
            rewind: 5.0,
        }
    }
}

impl ResumePolicy {
    /// Whether stopping at `position` leaves something to resume.
    pub fn decide(&self, position: f64, duration: Option<f64>) -> Decision {
        let duration = duration.filter(|duration| duration.is_finite() && *duration > 0.0);
        if !position.is_finite() || position < self.min_position {
            return Decision::Forget;
        }
        if let Some(duration) = duration {
            let margin = (duration * self.end_share).max(self.min_end_margin);
            if position >= duration - margin {
                return Decision::Forget;
            }
        }
        Decision::Save(ResumePoint { position, duration })
    }

    /// Where to start playback to resume from `point`.
    pub fn start_position(&self, point: &ResumePoint) -> f64 {
        (point.position - self.rewind).max(0.0)
    }
}

/// Decides when to save the position while a media item plays: often enough
/// that a crash loses little, rarely enough not to write on every frame.
#[derive(Debug, Clone)]
pub struct ResumeTracker {
    policy: ResumePolicy,
    /// The position last decided on.
    last: f64,
}

/// Seconds of playback between two saves while playing.
pub const SAVE_INTERVAL: f64 = 10.0;

impl ResumeTracker {
    /// For playback starting at `start` seconds.
    pub fn new(policy: ResumePolicy, start: f64) -> Self {
        Self {
            policy,
            last: start,
        }
    }

    /// Called with each position update. Returns a decision once the position
    /// has moved by the save interval since the last one, forward or back, as
    /// after a seek.
    pub fn progress(&mut self, position: f64, duration: Option<f64>) -> Option<Decision> {
        if !position.is_finite() || (position - self.last).abs() < SAVE_INTERVAL {
            return None;
        }
        Some(self.checkpoint(position, duration))
    }

    /// Called when playback pauses or stops: the position must be kept now.
    pub fn checkpoint(&mut self, position: f64, duration: Option<f64>) -> Decision {
        if position.is_finite() {
            self.last = position;
        }
        self.policy.decide(position, duration)
    }
}
