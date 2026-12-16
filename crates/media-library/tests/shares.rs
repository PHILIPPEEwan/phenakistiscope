//! SMB shares as sources, with a fake server: no network, no Samba needed.

use media_library::{
    Credentials, Error, Library, MountError, PasswordStore, ScanStatus, ShareField, ShareMounter,
    Shares, SmbAddress, SourceKind,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// One server, `nas`, with one share, `media`, that needs `demo` / `secret`.
/// The share's files are in a temporary folder.
struct FakeNas {
    root: tempfile::TempDir,
    down: AtomicBool,
    mounts: AtomicUsize,
}

impl FakeNas {
    fn new() -> Arc<Self> {
        let root = tempfile::tempdir().unwrap();
        for file in [
            "Films/Sintel (2010).mkv",
            "Films/tears_of_steel_720p.mov",
            "Music/notes.txt",
        ] {
            let path = root.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"video").unwrap();
        }
        Arc::new(Self {
            root,
            down: AtomicBool::new(false),
            mounts: AtomicUsize::new(0),
        })
    }
}

impl ShareMounter for FakeNas {
    fn mount(
        &self,
        address: &SmbAddress,
        credentials: Option<&Credentials>,
    ) -> Result<PathBuf, MountError> {
        self.mounts.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) || address.host() != "nas" {
            return Err(MountError::HostUnreachable);
        }
        if address.share() != "media" {
            return Err(MountError::ShareNotFound);
        }
        match credentials {
            Some(credentials)
                if credentials.username == "demo" && credentials.password == "secret" => {}
            _ => return Err(MountError::AccessDenied),
        }
        let path = address
            .folder()
            .iter()
            .fold(self.root.path().to_owned(), |path, part| path.join(part));
        if path.is_dir() {
            Ok(path)
        } else {
            Err(MountError::FolderNotFound)
        }
    }
}

/// A keyring in memory.
#[derive(Default)]
struct FakeKeyring {
    passwords: Mutex<HashMap<String, String>>,
}

impl PasswordStore for FakeKeyring {
    fn save(&self, location: &str, _: &str, password: &str) -> Result<(), String> {
        self.passwords
            .lock()
            .unwrap()
            .insert(location.to_owned(), password.to_owned());
        Ok(())
    }

    fn load(&self, location: &str) -> Result<Option<String>, String> {
        Ok(self.passwords.lock().unwrap().get(location).cloned())
    }

    fn delete(&self, location: &str) -> Result<(), String> {
        self.passwords.lock().unwrap().remove(location);
        Ok(())
    }
}

struct Fixture {
    folder: tempfile::TempDir,
    library: Library,
    nas: Arc<FakeNas>,
    keyring: Arc<FakeKeyring>,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut library = Library::open(&folder.path().join("library.sqlite3")).unwrap();
        let nas = FakeNas::new();
        let keyring = Arc::new(FakeKeyring::default());
        library.use_shares(Shares::new(nas.clone(), keyring.clone()));
        Self {
            folder,
            library,
            nas,
            keyring,
        }
    }

    fn refused(&mut self, address: &str, username: &str, password: &str) -> (ShareField, String) {
        match self.library.add_smb_source(address, username, password) {
            Err(Error::InvalidShare(problem)) => (problem.field, problem.message),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

#[test]
fn adds_a_share_and_keeps_its_password_in_the_keyring() {
    let mut fixture = Fixture::new();

    let source = fixture
        .library
        .add_smb_source(r"\\nas\media\Films", "demo", "secret")
        .unwrap();

    assert_eq!(source.kind, SourceKind::Smb);
    assert_eq!(source.name, "Films");
    assert_eq!(source.location, "smb://nas/media/Films");
    assert_eq!(source.username.as_deref(), Some("demo"));
    assert_eq!(
        fixture
            .keyring
            .load("smb://nas/media/Films")
            .unwrap()
            .as_deref(),
        Some("secret")
    );
    drop(fixture.library);
    let database = std::fs::read(fixture.folder.path().join("library.sqlite3")).unwrap();
    let wal = std::fs::read(fixture.folder.path().join("library.sqlite3-wal")).unwrap_or_default();
    for bytes in [database, wal] {
        assert!(
            !bytes.windows(6).any(|window| window == b"secret"),
            "the password is never in the database"
        );
    }
}

#[test]
fn scans_a_share_and_plays_its_files_from_their_mounted_path() {
    let mut fixture = Fixture::new();
    let source = fixture
        .library
        .add_smb_source("smb://nas/media/Films", "demo", "secret")
        .unwrap()
        .id;

    let report = fixture.library.scan_source(source, &mut |_| {}).unwrap();

    assert_eq!((report.status, report.added), (ScanStatus::Complete, 2));
    let sintel = &fixture.library.movies().unwrap()[0];
    assert_eq!(sintel.title, "Sintel");
    assert_eq!(
        fixture.library.file_path(sintel.file).unwrap(),
        Some(fixture.nas.root.path().join("Films/Sintel (2010).mkv"))
    );
}

#[test]
fn ties_each_refusal_to_its_field() {
    let mut fixture = Fixture::new();
    let cases = [
        ("", "", "", ShareField::Address, "Enter the address"),
        (
            "smb://nas",
            "demo",
            "secret",
            ShareField::Address,
            "Add the name of the shared folder",
        ),
        (
            "smb://box/media",
            "demo",
            "secret",
            ShareField::Address,
            "box didn't answer",
        ),
        (
            "smb://nas/photos",
            "demo",
            "secret",
            ShareField::Address,
            "no shared folder called photos",
        ),
        (
            "smb://nas/media/Series",
            "demo",
            "secret",
            ShareField::Address,
            "no folder called Series",
        ),
        (
            "smb://nas/media",
            "demo",
            "wrong",
            ShareField::Password,
            "was refused",
        ),
        (
            "smb://nas/media",
            "",
            "",
            ShareField::Username,
            "needs a user name and a password",
        ),
        (
            "smb://nas/media",
            "",
            "secret",
            ShareField::Username,
            "user name that goes with",
        ),
    ];
    for (address, username, password, field, message) in cases {
        let (found_field, found_message) = fixture.refused(address, username, password);
        assert_eq!(found_field, field, "{address}");
        assert!(
            found_message.contains(message),
            "{address}: {found_message}"
        );
    }
    assert!(fixture.library.sources().unwrap().is_empty());
    assert!(fixture.keyring.passwords.lock().unwrap().is_empty());
}

#[test]
fn refuses_a_share_already_added_or_overlapping() {
    let mut fixture = Fixture::new();
    fixture
        .library
        .add_smb_source("smb://nas/media/Films", "demo", "secret")
        .unwrap();

    let (field, message) = fixture.refused("smb://NAS/media/Films/", "demo", "secret");
    assert_eq!(field, ShareField::Address);
    assert!(message.contains("already in the library"), "{message}");
    let (_, message) = fixture.refused("smb://nas/media", "demo", "secret");
    assert!(message.contains("overlaps"), "{message}");
}

#[test]
fn an_unreachable_share_keeps_the_library_usable() {
    let mut fixture = Fixture::new();
    let source = fixture
        .library
        .add_smb_source("smb://nas/media/Films", "demo", "secret")
        .unwrap()
        .id;
    fixture.library.scan_source(source, &mut |_| {}).unwrap();
    fixture.nas.down.store(true, Ordering::SeqCst);

    let report = fixture.library.scan_source(source, &mut |_| {}).unwrap();

    assert_eq!(report.status, ScanStatus::Unreachable);
    assert!(
        report.problems[0].contains("didn't answer"),
        "{:?}",
        report.problems
    );
    let movies = fixture.library.movies().unwrap();
    assert_eq!(movies.len(), 2, "the library keeps what it knew");
    assert!(!movies[0].missing);
    assert_eq!(fixture.library.file_path(movies[0].file).unwrap(), None);
    let saved = fixture.library.source(source).unwrap().unwrap();
    assert_eq!(saved.scan_status, Some(ScanStatus::Unreachable));
}

#[test]
fn a_share_whose_password_changed_asks_for_it_again() {
    let mut fixture = Fixture::new();
    let source = fixture
        .library
        .add_smb_source("smb://nas/media/Films", "demo", "secret")
        .unwrap()
        .id;
    fixture
        .keyring
        .save("smb://nas/media/Films", "demo", "old")
        .unwrap();

    let report = fixture.library.scan_source(source, &mut |_| {}).unwrap();
    assert_eq!(report.status, ScanStatus::Unreachable);
    assert!(
        report.problems[0].contains("Enter them again"),
        "{:?}",
        report.problems
    );

    fixture
        .library
        .set_share_credentials(source, "demo", "secret")
        .unwrap();
    let report = fixture.library.scan_source(source, &mut |_| {}).unwrap();
    assert_eq!(report.status, ScanStatus::Complete);
}

#[test]
fn removing_a_share_forgets_its_password() {
    let mut fixture = Fixture::new();
    let source = fixture
        .library
        .add_smb_source("smb://nas/media/Films", "demo", "secret")
        .unwrap()
        .id;

    fixture.library.remove_source(source).unwrap();

    assert!(fixture.keyring.passwords.lock().unwrap().is_empty());
}

#[test]
fn without_shares_an_smb_source_is_unreachable() {
    let mut library = Library::open_in_memory().unwrap();
    assert!(matches!(
        library.add_smb_source("smb://nas/media", "demo", "secret"),
        Err(Error::SharesUnavailable)
    ));
}
