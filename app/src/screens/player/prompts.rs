//! The questions the player asks: resume or start over, and the next episode.
//! Built as plain data, so their wording is tested without a display.

use crate::player::format_time;
use crate::shell::Prompt;
use media_library::resume::ResumePoint;

/// How long the next episode waits before it starts, in seconds.
pub const NEXT_EPISODE_DELAY: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeChoice {
    Resume,
    StartOver,
    /// Back: neither, the user leaves the player.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextChoice {
    PlayNow,
    /// Back, or Cancel: the user stops there.
    Stop,
}

/// Offers to resume `title` from `point`, with Resume focused.
pub fn resume(title: &str, point: &ResumePoint, resume_at: f64) -> Prompt<ResumeChoice> {
    let stopped_at = match point.duration {
        Some(duration) => format!(
            "You stopped at {} of {}.",
            format_time(point.position),
            format_time(duration)
        ),
        None => format!("You stopped at {}.", format_time(point.position)),
    };
    Prompt {
        heading: format!("Resume {title}?"),
        message: stopped_at,
        choices: vec![
            (
                format!("Resume from {}", format_time(resume_at)),
                ResumeChoice::Resume,
            ),
            ("Start over".to_owned(), ResumeChoice::StartOver),
        ],
        focus: 0,
        cancel: ResumeChoice::Cancel,
    }
}

/// Announces the next episode, which starts by itself after the countdown,
/// with Play now focused.
pub fn next_episode(title: &str) -> Prompt<NextChoice> {
    Prompt {
        heading: format!("Up next: {title}"),
        message: starts_in(NEXT_EPISODE_DELAY),
        choices: vec![
            ("Play now".to_owned(), NextChoice::PlayNow),
            ("Cancel".to_owned(), NextChoice::Stop),
        ],
        focus: 0,
        cancel: NextChoice::Stop,
    }
}

/// The countdown's line.
pub fn starts_in(seconds: u32) -> String {
    match seconds {
        1 => "Starts in 1 second.".to_owned(),
        seconds => format!("Starts in {seconds} seconds."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where_the_user_stopped() {
        let point = ResumePoint {
            position: 754.0,
            duration: Some(5400.0),
        };
        let prompt = resume("Sintel (2010)", &point, 749.0);
        assert_eq!(prompt.heading, "Resume Sintel (2010)?");
        assert_eq!(prompt.message, "You stopped at 12:34 of 1:30:00.");
        assert_eq!(prompt.choices[0].0, "Resume from 12:29");
        assert_eq!(prompt.choices[prompt.focus].1, ResumeChoice::Resume);
        assert_eq!(prompt.cancel, ResumeChoice::Cancel);
    }

    #[test]
    fn leaves_out_an_unknown_length() {
        let point = ResumePoint {
            position: 75.0,
            duration: None,
        };
        assert_eq!(resume("Live", &point, 70.0).message, "You stopped at 1:15.");
    }

    #[test]
    fn counts_down_to_the_next_episode() {
        let prompt = next_episode("Caminandes · S01E02");
        assert_eq!(prompt.heading, "Up next: Caminandes · S01E02");
        assert_eq!(prompt.message, "Starts in 10 seconds.");
        assert_eq!(prompt.choices[prompt.focus].1, NextChoice::PlayNow);
        assert_eq!(prompt.cancel, NextChoice::Stop);
        assert_eq!(starts_in(1), "Starts in 1 second.");
    }
}
