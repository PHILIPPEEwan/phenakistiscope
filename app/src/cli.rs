//! The command line: which folders the library shows, and what to play first.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "Usage: phenakistiscope [FOLDER...] [FILE-OR-URL]

Opens the media center fullscreen, on the home screen.
  FOLDER         show the videos of this folder in the library, instead of
                 the Videos folder; can be given several times
  FILE-OR-URL    play this video right away; Back then opens the home screen

Remote keys:
  Arrows          move the focus; in the player, Left and Right seek 10 s,
                  Up and Down open the audio and subtitles menu
  Enter           choose; in the player, play / pause
  Space           play / pause
  Escape, Back    go back, or close what is open
  F11             toggle fullscreen

Subtitle files next to a video are loaded when their name contains the
video's name (Film.en.srt, Film - French.srt), also from a Subs folder.";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Folders to show in the library. Empty means the default folder.
    pub folders: Vec<PathBuf>,
    /// A file or URL to play once the app has started.
    pub play: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run(Options),
    Help,
}

/// Reads the arguments after the program name. `is_folder` says whether an
/// argument names an existing folder; tests pass their own.
pub fn parse(
    arguments: impl IntoIterator<Item = OsString>,
    is_folder: impl Fn(&str) -> bool,
) -> Result<Command, String> {
    let mut options = Options::default();
    for argument in arguments {
        let argument = argument
            .into_string()
            .map_err(|argument| format!("{argument:?} is not valid UTF-8"))?;
        match argument.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            option if option.starts_with('-') && option.len() > 1 => {
                return Err(format!("unknown option {option}"));
            }
            _ if is_folder(&argument) => options.folders.push(argument.into()),
            _ if options.play.is_some() => {
                return Err(format!(
                    "only one file can be played, {argument} is one too many"
                ));
            }
            _ => options.play = Some(argument),
        }
    }
    Ok(Command::Run(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(arguments: &[&str]) -> Result<Command, String> {
        parse(arguments.iter().map(OsString::from), |argument| {
            argument.ends_with('/')
        })
    }

    #[test]
    fn runs_with_no_arguments() {
        assert_eq!(parse_strs(&[]), Ok(Command::Run(Options::default())));
    }

    #[test]
    fn sorts_folders_from_the_file_to_play() {
        assert_eq!(
            parse_strs(&["films/", "Film.mkv", "series/"]),
            Ok(Command::Run(Options {
                folders: vec!["films/".into(), "series/".into()],
                play: Some("Film.mkv".to_owned()),
            }))
        );
    }

    #[test]
    fn accepts_a_url() {
        assert_eq!(
            parse_strs(&["https://example.org/film.webm"]),
            Ok(Command::Run(Options {
                play: Some("https://example.org/film.webm".to_owned()),
                ..Options::default()
            }))
        );
    }

    #[test]
    fn shows_help() {
        assert_eq!(parse_strs(&["films/", "--help"]), Ok(Command::Help));
        assert_eq!(parse_strs(&["-h"]), Ok(Command::Help));
    }

    #[test]
    fn rejects_unknown_options_and_a_second_file() {
        assert!(parse_strs(&["--fullscreen"]).is_err());
        assert!(parse_strs(&["a.mkv", "b.mkv"]).is_err());
    }

    #[test]
    fn takes_a_lone_dash_as_a_file_name() {
        assert_eq!(
            parse_strs(&["-"]),
            Ok(Command::Run(Options {
                play: Some("-".to_owned()),
                ..Options::default()
            }))
        );
    }
}
