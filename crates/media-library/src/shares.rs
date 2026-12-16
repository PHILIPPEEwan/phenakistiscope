//! SMB shares, on a NAS or another computer: their addresses, mounting them,
//! and keeping their passwords in the system keyring.
//!
//! A share is mounted through GVfs, the virtual file system of GNOME, which
//! also gives it a path on this machine: the scanner lists it like a local
//! folder, and mpv plays its files from that path. See ADR-0008.

use futures_lite::FutureExt;
use gio::prelude::*;
use std::cell::Cell;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long mounting a share may take before giving up.
const MOUNT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the server may take to accept a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The port of SMB, when the address doesn't give one.
const SMB_PORT: u16 = 445;
/// Identifies the app's items in the keyring.
const KEYRING_APPLICATION: &str = "org.phenakistiscope.Phenakistiscope";

/// The address of a folder on an SMB share: `smb://host/share/folder`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmbAddress {
    host: String,
    share: String,
    folder: Vec<String>,
}

/// The field of the share form a problem belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareField {
    Address,
    Username,
    Password,
}

/// A share the user tried to add was refused. The message says why and what
/// to do: the form shows it next to `field`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidShare {
    pub field: ShareField,
    pub message: String,
}

impl InvalidShare {
    fn new(field: ShareField, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl fmt::Display for InvalidShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InvalidShare {}

impl SmbAddress {
    /// Reads an address as the user types it: `smb://nas/films`,
    /// `\\nas\films`, `//nas/films` or `nas/films`, with or without a folder
    /// inside the share.
    pub fn parse(input: &str) -> Result<Self, InvalidShare> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(InvalidShare::new(
                ShareField::Address,
                "Enter the address of the share, such as smb://nas.local/films.",
            ));
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("://") && !lower.starts_with("smb://") {
            return Err(InvalidShare::new(
                ShareField::Address,
                "Only SMB shares are supported. The address starts with smb://, such as smb://nas.local/films.",
            ));
        }
        let path = trimmed
            .get(if lower.starts_with("smb://") { 6 } else { 0 }..)
            .unwrap_or_default()
            .replace('\\', "/");
        let mut parts = path.split('/').filter(|part| !part.is_empty());
        let host = parts.next().unwrap_or_default().to_owned();
        let Some(share) = parts.next().map(str::to_owned) else {
            return Err(InvalidShare::new(
                ShareField::Address,
                format!(
                    "Add the name of the shared folder after the server, such as smb://{}/films.",
                    if host.is_empty() { "nas.local" } else { &host }
                ),
            ));
        };
        if host.contains(['@', ' ']) || host.starts_with(':') {
            return Err(InvalidShare::new(
                ShareField::Address,
                "The server's name is not valid. Use its name or its IP address, such as smb://192.168.1.20/films, and put the user name in its own field.",
            ));
        }
        Ok(Self {
            host,
            share,
            folder: parts.map(str::to_owned).collect(),
        })
    }

    /// The address of the folder: `smb://host/share/folder`.
    pub fn uri(&self) -> String {
        let mut uri = self.share_uri();
        for part in &self.folder {
            uri.push('/');
            uri.push_str(part);
        }
        uri
    }

    /// The address of the share itself: `smb://host/share`.
    pub fn share_uri(&self) -> String {
        format!("smb://{}/{}", self.host, self.share)
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn share(&self) -> &str {
        &self.share
    }

    /// The folders inside the share, from its root.
    pub fn folder(&self) -> &[String] {
        &self.folder
    }

    /// The name shown for the source: the folder's name, or the share's.
    pub fn name(&self) -> &str {
        self.folder.last().unwrap_or(&self.share)
    }

    /// Whether this folder and `other` are on the same share, with one of
    /// them inside the other: their files would be counted twice.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.host.eq_ignore_ascii_case(&other.host)
            && self.share.eq_ignore_ascii_case(&other.share)
            && (self.folder.starts_with(&other.folder) || other.folder.starts_with(&self.folder))
    }
}

/// A user name and its password, for a share.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print a password, not even in a log.
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// Why a share couldn't be mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MountError {
    /// The server didn't answer, or doesn't exist.
    HostUnreachable,
    /// The server has no share with this name.
    ShareNotFound,
    /// The share has no such folder.
    FolderNotFound,
    /// The share needs a user name and password, or refused them.
    AccessDenied,
    /// The server took too long to answer.
    TimedOut,
    /// The share is mounted, but has no path on this machine: GVfs's FUSE
    /// part is missing.
    NoLocalPath,
    /// Anything else, with the system's message.
    Other(String),
}

/// Mounts shares, and gives the local path of a folder on them.
pub trait ShareMounter: Send + Sync {
    /// Mounts the share if needed, with `credentials` if given, and returns
    /// the local path of the folder at `address`.
    fn mount(
        &self,
        address: &SmbAddress,
        credentials: Option<&Credentials>,
    ) -> Result<PathBuf, MountError>;
}

/// Keeps the passwords of shares.
pub trait PasswordStore: Send + Sync {
    /// Saves the password of the share at `location`, replacing any other.
    fn save(&self, location: &str, username: &str, password: &str) -> Result<(), String>;
    /// The password saved for the share at `location`.
    fn load(&self, location: &str) -> Result<Option<String>, String>;
    /// Forgets the password of the share at `location`.
    fn delete(&self, location: &str) -> Result<(), String>;
}

/// How the library reaches shares: what mounts them, and where their
/// passwords are.
#[derive(Clone)]
pub struct Shares {
    pub(crate) mounter: Arc<dyn ShareMounter>,
    pub(crate) passwords: Arc<dyn PasswordStore>,
}

impl Shares {
    /// Shares mounted through GVfs, with their passwords in the system keyring.
    pub fn system() -> Self {
        Self::new(Arc::new(GvfsMounter), Arc::new(SystemKeyring))
    }

    /// Shares reached through `mounter`, with their passwords in `passwords`.
    pub fn new(mounter: Arc<dyn ShareMounter>, passwords: Arc<dyn PasswordStore>) -> Self {
        Self { mounter, passwords }
    }

    /// Mounts the share of a source, with its saved password, and returns the
    /// local path of its folder.
    pub(crate) fn mount_source(
        &self,
        location: &str,
        username: Option<&str>,
    ) -> Result<PathBuf, MountError> {
        let address =
            SmbAddress::parse(location).map_err(|problem| MountError::Other(problem.message))?;
        let credentials = match username {
            Some(username) => {
                let password = self
                    .passwords
                    .load(location)
                    .map_err(MountError::Other)?
                    .unwrap_or_default();
                Some(Credentials {
                    username: username.to_owned(),
                    password,
                })
            }
            None => None,
        };
        self.mounter.mount(&address, credentials.as_ref())
    }
}

/// What to tell the user when a source's share can't be mounted for a scan.
pub(crate) fn describe_for_scan(error: &MountError, location: &str) -> String {
    match error {
        MountError::HostUnreachable | MountError::TimedOut => format!(
            "The share {location} didn't answer. Check that the server is on, and on the same network. The library keeps what it knew."
        ),
        MountError::ShareNotFound | MountError::FolderNotFound => format!(
            "The share {location} no longer exists, or was renamed. The library keeps what it knew: remove the source if it is gone for good."
        ),
        MountError::AccessDenied => format!(
            "The share {location} refused its user name or password. Enter them again in the source's settings."
        ),
        MountError::NoLocalPath => "Network shares need GVfs with FUSE (the gvfs-fuse package). Install it, then scan again.".to_owned(),
        MountError::Other(message) => format!("The share {location} couldn't be opened ({message})."),
    }
}

/// What to tell the user when a share they are adding can't be mounted.
pub(crate) fn describe_for_form(
    error: &MountError,
    address: &SmbAddress,
    with_credentials: bool,
) -> InvalidShare {
    let host = address.host();
    match error {
        MountError::HostUnreachable => InvalidShare::new(
            ShareField::Address,
            format!(
                "The server {host} didn't answer. Check its name or IP address, and that it is on the same network."
            ),
        ),
        MountError::TimedOut => InvalidShare::new(
            ShareField::Address,
            format!(
                "The server {host} took too long to answer. Check that it is on, then try again."
            ),
        ),
        MountError::ShareNotFound => InvalidShare::new(
            ShareField::Address,
            format!(
                "The server {host} has no shared folder called {}. Check the name of the share in the server's settings.",
                address.share
            ),
        ),
        MountError::FolderNotFound => InvalidShare::new(
            ShareField::Address,
            format!(
                "The share has no folder called {}. Check the path after the share's name.",
                address.folder.join("/")
            ),
        ),
        MountError::AccessDenied if with_credentials => InvalidShare::new(
            ShareField::Password,
            "The user name or password was refused. Use those of an account on the server.",
        ),
        MountError::AccessDenied => InvalidShare::new(
            ShareField::Username,
            "This share needs a user name and a password.",
        ),
        MountError::NoLocalPath => InvalidShare::new(
            ShareField::Address,
            "Network shares need GVfs with FUSE (the gvfs-fuse package). Install it, then try again.",
        ),
        MountError::Other(message) => InvalidShare::new(
            ShareField::Address,
            format!("The share couldn't be opened ({message}). Check the address, then try again."),
        ),
    }
}

/// Mounts shares through GVfs, with GIO.
pub struct GvfsMounter;

impl ShareMounter for GvfsMounter {
    fn mount(
        &self,
        address: &SmbAddress,
        credentials: Option<&Credentials>,
    ) -> Result<PathBuf, MountError> {
        // GVfs reports an unknown or silent server in words, in the user's
        // language: checking the connection first tells them apart reliably,
        // and fails fast.
        check_server(address.host())?;
        // GIO calls back through a main context: this thread gets its own.
        let context = gio::glib::MainContext::new();
        context
            .with_thread_default(|| context.block_on(mount_with_gio(address, credentials)))
            .map_err(|error| MountError::Other(error.to_string()))?
    }
}

async fn mount_with_gio(
    address: &SmbAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, MountError> {
    let share = gio::File::for_uri(&address.share_uri());
    let operation = gio::MountOperation::new();
    // The password is ours to keep, in our own keyring item: GVfs must not
    // save another copy.
    operation.set_password_save(gio::PasswordSave::Never);
    let credentials = credentials.cloned();
    let asked = Cell::new(false);
    operation.connect_ask_password(move |operation, _, _, _, _| match &credentials {
        // Answering twice with the same password would loop: GVfs asks again
        // when it is refused.
        Some(credentials) if !asked.replace(true) => {
            operation.set_username(Some(&credentials.username));
            operation.set_password(Some(&credentials.password));
            operation.reply(gio::MountOperationResult::Handled);
        }
        _ => operation.reply(gio::MountOperationResult::Aborted),
    });
    let mount = share.mount_enclosing_volume_future(gio::MountMountFlags::NONE, Some(&operation));
    let timeout = async {
        gio::glib::timeout_future(MOUNT_TIMEOUT).await;
        Err(gio::glib::Error::new(
            gio::IOErrorEnum::TimedOut,
            "timed out",
        ))
    };
    match mount.or(timeout).await {
        Ok(()) => {}
        Err(error) if error.matches(gio::IOErrorEnum::AlreadyMounted) => {}
        Err(error) => return Err(classify(&error)),
    }
    let folder = gio::File::for_uri(&address.uri());
    let path = folder.path().ok_or(MountError::NoLocalPath)?;
    if !path.is_dir() {
        return Err(MountError::FolderNotFound);
    }
    Ok(path)
}

/// Checks that the server accepts connections on the SMB port.
fn check_server(host: &str) -> Result<(), MountError> {
    use std::net::{TcpStream, ToSocketAddrs};
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') => {
            (name, port.parse().map_err(|_| MountError::HostUnreachable)?)
        }
        _ => (host, SMB_PORT),
    };
    let addresses = (name, port)
        .to_socket_addrs()
        .map_err(|_| MountError::HostUnreachable)?;
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                return Err(MountError::TimedOut);
            }
            Err(_) => {}
        }
    }
    Err(MountError::HostUnreachable)
}

fn classify(error: &gio::glib::Error) -> MountError {
    use gio::IOErrorEnum::{
        ConnectionRefused, FailedHandled, HostNotFound, HostUnreachable, NetworkUnreachable,
        NotFound, PermissionDenied, TimedOut,
    };
    match error.kind::<gio::IOErrorEnum>() {
        Some(TimedOut) => MountError::TimedOut,
        Some(HostNotFound | HostUnreachable | NetworkUnreachable | ConnectionRefused) => {
            MountError::HostUnreachable
        }
        Some(NotFound) => MountError::ShareNotFound,
        Some(PermissionDenied | FailedHandled) => MountError::AccessDenied,
        _ => MountError::Other(error.message().to_owned()),
    }
}

/// Keeps share passwords in the system keyring: GNOME Keyring or KWallet
/// outside the Flatpak, the Secret portal inside.
pub struct SystemKeyring;

impl SystemKeyring {
    fn attributes(location: &str) -> [(&'static str, &str); 2] {
        [("application", KEYRING_APPLICATION), ("share", location)]
    }
}

impl PasswordStore for SystemKeyring {
    fn save(&self, location: &str, username: &str, password: &str) -> Result<(), String> {
        futures_lite::future::block_on(async {
            let keyring = oo7::Keyring::new().await?;
            keyring
                .create_item(
                    &format!("Phenakistiscope: password of {username} on {location}"),
                    &Self::attributes(location),
                    password,
                    true,
                )
                .await
        })
        .map_err(|error| error.to_string())
    }

    fn load(&self, location: &str) -> Result<Option<String>, String> {
        futures_lite::future::block_on(async {
            let keyring = oo7::Keyring::new().await?;
            let items = keyring.search_items(&Self::attributes(location)).await?;
            match items.first() {
                Some(item) => {
                    let secret = item.secret().await?;
                    Ok(Some(
                        String::from_utf8_lossy(secret.as_bytes()).into_owned(),
                    ))
                }
                None => Ok(None),
            }
        })
        .map_err(|error: oo7::Error| error.to_string())
    }

    fn delete(&self, location: &str) -> Result<(), String> {
        futures_lite::future::block_on(async {
            oo7::Keyring::new()
                .await?
                .delete(&Self::attributes(location))
                .await
        })
        .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &str) -> SmbAddress {
        SmbAddress::parse(input).unwrap()
    }

    #[test]
    fn reads_addresses_as_users_type_them() {
        for input in [
            "smb://nas.local/films",
            "SMB://nas.local/films/",
            r"\\nas.local\films",
            "//nas.local/films",
            "nas.local/films",
            "  smb://nas.local//films  ",
        ] {
            assert_eq!(parse(input).uri(), "smb://nas.local/films", "{input:?}");
        }
        let folder = parse(r"\\192.168.1.20\Media\Films\Blender");
        assert_eq!(folder.uri(), "smb://192.168.1.20/Media/Films/Blender");
        assert_eq!(folder.share_uri(), "smb://192.168.1.20/Media");
        assert_eq!(folder.name(), "Blender");
        assert_eq!(parse("nas/films").name(), "films");
    }

    #[test]
    fn explains_what_is_wrong_with_an_address() {
        for (input, expected) in [
            ("", "Enter the address"),
            ("smb://nas.local", "Add the name of the shared folder"),
            ("nas.local", "smb://nas.local/films"),
            ("ftp://nas.local/films", "Only SMB shares"),
            (
                "smb://alex@nas.local/films",
                "put the user name in its own field",
            ),
        ] {
            let problem = SmbAddress::parse(input).unwrap_err();
            assert_eq!(problem.field, ShareField::Address);
            assert!(
                problem.message.contains(expected),
                "{input:?}: {}",
                problem.message
            );
        }
    }

    #[test]
    fn finds_folders_that_overlap() {
        let films = parse("smb://nas/media/films");
        assert!(films.overlaps(&parse("smb://NAS/Media")));
        assert!(films.overlaps(&parse("smb://nas/media/films/blender")));
        assert!(!films.overlaps(&parse("smb://nas/media/music")));
        assert!(!films.overlaps(&parse("smb://other/media/films")));
    }

    #[test]
    fn never_prints_a_password() {
        let credentials = Credentials {
            username: "demo".to_owned(),
            password: "hunter2".to_owned(),
        };
        assert!(!format!("{credentials:?}").contains("hunter2"));
    }
}
