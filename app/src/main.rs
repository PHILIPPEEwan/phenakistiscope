mod cli;
mod gl;
mod media;
mod player;
mod remote;
mod screens;
mod shell;
mod track_menu;
mod tracks;
mod video_view;

use anyhow::Result;
use cli::{Command, Options, USAGE};
use gtk::prelude::*;
use gtk::{gdk, glib};
use media::Media;
use media_library::positions::{FileStore, MemoryStore};
use player::Player;
use screens::{HomeScreen, LibraryScreen, PlayerScreen, Positions, SettingsScreen};
use shell::{Route, ScreenId, Shell};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const APP_ID: &str = "org.phenakistiscope.Phenakistiscope";
const STYLE: &str = include_str!("style.css");

fn main() -> glib::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let options = match cli::parse(std::env::args_os().skip(1), |argument| {
        Path::new(argument).is_dir()
    }) {
        Ok(Command::Run(options)) => options,
        Ok(Command::Help) => {
            println!("{USAGE}");
            return glib::ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("phenakistiscope: {message}\n\n{USAGE}");
            return glib::ExitCode::FAILURE;
        }
    };

    let app = gtk::Application::builder().application_id(APP_ID).build();
    // The shell lives as long as the app; screens only hold weak references
    // to it.
    let shell: Rc<RefCell<Option<Shell>>> = Rc::default();
    let failed = Rc::new(std::cell::Cell::new(false));
    app.connect_activate({
        let (shell, failed) = (Rc::clone(&shell), Rc::clone(&failed));
        move |app| {
            // Launching the app again while it runs brings its window back.
            if let Some(window) = app.active_window() {
                window.present();
                return;
            }
            match build_ui(app, &options) {
                Ok(built) => *shell.borrow_mut() = Some(built),
                Err(error) => {
                    log::error!("{error:#}");
                    failed.set(true);
                    app.quit();
                }
            }
        }
    });
    let code = app.run_with_args::<&str>(&[]);
    if failed.get() {
        glib::ExitCode::FAILURE
    } else {
        code
    }
}

fn build_ui(app: &gtk::Application, options: &Options) -> Result<Shell> {
    load_style();
    // Dark widgets suit a screen watched in a dark room, and match the panels
    // drawn over the video.
    if let Some(settings) = gtk::Settings::default() {
        prefer_dark(&settings);
    }
    let (player, events_ready) = Player::new()?;
    let folders = library_folders(options);

    let shell = Shell::new(app);
    let navigator = shell.navigator();
    shell.add_screen(ScreenId::Home, Rc::new(HomeScreen::new(&navigator)));
    shell.add_screen(
        ScreenId::Library,
        Rc::new(LibraryScreen::new(&navigator, folders.clone())),
    );
    shell.add_screen(ScreenId::Settings, Rc::new(SettingsScreen::new(&folders)));
    shell.add_screen(
        ScreenId::Player,
        Rc::new(PlayerScreen::new(
            player,
            events_ready,
            &navigator,
            open_positions(),
        )),
    );

    shell.start(Route::Home);
    if let Some(location) = &options.play {
        navigator.go(Route::Player(Media::from_location(location)));
    }
    Ok(shell)
}

/// The folders given on the command line, or else the user's Videos folder.
fn library_folders(options: &Options) -> Vec<PathBuf> {
    if !options.folders.is_empty() {
        return options.folders.clone();
    }
    let videos = glib::user_special_dir(glib::UserDirectory::Videos)
        .unwrap_or_else(|| glib::home_dir().join("Videos"));
    vec![videos]
}

/// Where the user stopped each media item, kept in the data folder.
///
/// Until the library database exists (#61), the points have a file of their
/// own. If it can't be read, positions are kept until the app quits.
fn open_positions() -> Positions {
    let path = glib::user_data_dir()
        .join("phenakistiscope")
        .join("resume-points.tsv");
    match FileStore::open(&path) {
        Ok(store) => {
            if store.skipped_lines() > 0 {
                log::warn!(
                    "skipped {} unreadable lines of {}",
                    store.skipped_lines(),
                    path.display()
                );
            }
            Rc::new(RefCell::new(store))
        }
        Err(error) => {
            log::error!(
                "cannot read {}: {error}; resume points won't be kept after the app quits",
                path.display()
            );
            Rc::new(RefCell::new(MemoryStore::default()))
        }
    }
}

/// GTK 4.20 replaced gtk-application-prefer-dark-theme with an enum setting,
/// and warns when the old one is used. The app builds against an older GTK
/// API, so the new setting is looked up by name.
fn prefer_dark(settings: &gtk::Settings) {
    const COLOR_SCHEME: &str = "gtk-interface-color-scheme";
    let dark = settings
        .find_property(COLOR_SCHEME)
        .and_then(|property| glib::EnumClass::with_type(property.value_type()))
        .and_then(|scheme| scheme.to_value_by_nick("dark"));
    match dark {
        Some(dark) => settings.set_property_from_value(COLOR_SCHEME, &dark),
        None => settings.set_gtk_application_prefer_dark_theme(true),
    }
}

fn load_style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
