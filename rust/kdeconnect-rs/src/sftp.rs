//! Port of `SftpPlugin`'s server side, `SimpleSftpServer` and `NativeStorageFileSystemFactory`
//! on russh: an SSH server on the first free port from 1739 to 1764 offering only the `sftp`
//! subsystem, for user `kdeconnect` with the paired device's key or a fresh 28-letter password.
//! The packet, password and storage-dir rules come from the gated `sftpapi-rs` port.
//!
//! Deviation on purpose: Android exposes the whole native file system from "/", and only
//! falls back to showing the way to the storage folders where Android refuses access. Here
//! access is always limited to the shared folders: their ancestors always show only the way to
//! them, everything else is refused, and symbolic links cannot lead out of them.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use rand::Rng;
use russh::server::{Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode,
    Version,
};
use sftpapi_rs::port::sftp::{self, JPath, PasswordAuthenticator, StorageDirs};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const PORT_MIN: u16 = 1739;
pub const PORT_MAX: u16 = 1764;
pub const SFTP_NO_STORAGE_LOCATIONS_CONFIGURED: &str = "No storage locations configured";
pub const SFTP_COULD_NOT_DETERMINE_IP: &str = "Could not determine local IP address";

/// `RandomHelper.randomString`: letters and digits from a secure source.
pub fn random_string(length: usize) -> String {
    const SYMBOLS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..length).map(|_| SYMBOLS[rng.random_range(0..SYMBOLS.len())] as char).collect()
}

/// The shared folders: as given (sent to the peer) and canonical (for the checks).
#[derive(Debug, Clone)]
pub struct Storage {
    pub paths: Vec<String>,
    pub names: Vec<String>,
    canonical: Vec<PathBuf>,
}

impl Storage {
    pub fn new(dirs: &[PathBuf]) -> io::Result<Storage> {
        let mut storage = Storage { paths: Vec::new(), names: Vec::new(), canonical: Vec::new() };
        for dir in dirs {
            let canonical = std::fs::canonicalize(dir)?;
            if !canonical.is_dir() {
                return Err(io::Error::other(format!("{} is not a folder", dir.display())));
            }
            storage.paths.push(canonical.to_string_lossy().into_owned());
            storage
                .names
                .push(canonical.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()));
            storage.canonical.push(canonical);
        }
        Ok(storage)
    }

    fn dirs(&self) -> StorageDirs {
        StorageDirs::new(&self.paths, "/")
    }
}

/// Where an SFTP path lands.
enum Place {
    /// In a shared folder: the real path.
    Inside(PathBuf),
    /// An ancestor of shared folders: shown as a folder that leads to them.
    Ancestor(String),
    Outside,
}

fn normalize(path: &str) -> String {
    // The user's home is "/", so relative paths start there.
    JPath::of(path).to_absolute(&JPath::of("/")).normalize().to_string_java()
}

/// Bytes of an RSA modulus or exponent without leading zeros.
fn trim(b: &[u8]) -> &[u8] {
    let i = b.iter().position(|&x| x != 0).unwrap_or(b.len());
    &b[i..]
}

/// `SimplePublicKeyAuthenticator`: is `key` the public key of the paired device's certificate?
pub fn key_matches_certificate(key: &russh::keys::PublicKey, certificate: &[u8]) -> bool {
    use x509_parser::public_key::PublicKey as X509Key;
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(certificate) else { return false };
    let Ok(parsed) = cert.public_key().parsed() else { return false };
    let data = key.key_data();
    match (parsed, data.rsa(), data.ecdsa()) {
        (X509Key::RSA(rsa), Some(k), _) => {
            trim(rsa.modulus) == trim(k.n().as_bytes()) && trim(rsa.exponent) == trim(k.e().as_bytes())
        }
        (X509Key::EC(point), _, Some(k)) => point.data() == k.as_sec1_bytes(),
        _ => false,
    }
}

/// The running `SimpleSftpServer` of one device.
pub struct SftpServer {
    pub port: u16,
    password: Arc<Mutex<PasswordAuthenticator>>,
    device_certificate: Arc<Mutex<Vec<u8>>>,
    accept: tokio::task::JoinHandle<()>,
}

impl Drop for SftpServer {
    fn drop(&mut self) {
        self.accept.abort();
    }
}

impl SftpServer {
    /// `initialize` and `start`: the host key is this device's own key, as on Android.
    pub fn start(key_pem: &str, device_certificate: Vec<u8>, storage: Storage) -> io::Result<SftpServer> {
        let host_key = russh::keys::decode_secret_key(key_pem, None).map_err(io::Error::other)?;
        let mut listener = None;
        for port in PORT_MIN..=PORT_MAX {
            if let Ok(l) = std::net::TcpListener::bind(("0.0.0.0", port)) {
                l.set_nonblocking(true)?;
                listener = Some(TcpListener::from_std(l)?);
                break;
            }
        }
        let listener = listener.ok_or_else(|| io::Error::other("No free port for the SFTP server"))?;
        let port = listener.local_addr()?.port();
        let password = Arc::new(Mutex::new(PasswordAuthenticator::new(&random_string(28))));
        let device_certificate = Arc::new(Mutex::new(device_certificate));
        let config = Arc::new(russh::server::Config {
            keys: vec![host_key],
            auth_rejection_time: Duration::from_secs(1),
            auth_rejection_time_initial: Some(Duration::ZERO),
            inactivity_timeout: Some(Duration::from_secs(3600)),
            ..Default::default()
        });
        let storage = Arc::new(storage);
        let (pw, cert) = (password.clone(), device_certificate.clone());
        let accept = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { continue };
                let _ = stream.set_nodelay(true);
                let handler = SshHandler {
                    password: pw.clone(),
                    device_certificate: cert.clone(),
                    storage: storage.clone(),
                    channels: HashMap::new(),
                };
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, stream, handler).await {
                        let _ = session.await;
                    }
                });
            }
        });
        Ok(SftpServer { port, password, device_certificate, accept })
    }

    /// `regeneratePassword`.
    pub fn regenerate_password(&self) -> String {
        let password = random_string(28);
        *self.password.lock().unwrap() = PasswordAuthenticator::new(&password);
        password
    }

    pub fn set_device_certificate(&self, certificate: Vec<u8>) {
        *self.device_certificate.lock().unwrap() = certificate;
    }
}

struct SshHandler {
    password: Arc<Mutex<PasswordAuthenticator>>,
    device_certificate: Arc<Mutex<Vec<u8>>>,
    storage: Arc<Storage>,
    channels: HashMap<ChannelId, Channel<Msg>>,
}

impl russh::server::Handler for SshHandler {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        if self.password.lock().unwrap().authenticate(user, password) {
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let cert = self.device_certificate.lock().unwrap().clone();
        if user == sftp::USER && key_matches_certificate(key.public_key, &cert) {
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.close(channel)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match self.channels.remove(&channel_id) {
            Some(channel) if name == "sftp" => {
                session.channel_success(channel_id)?;
                let fs = SftpFs { storage: self.storage.clone(), handles: HashMap::new(), next_handle: 0 };
                tokio::spawn(russh_sftp::server::run(channel.into_stream(), fs));
            }
            _ => session.channel_failure(channel_id)?,
        }
        Ok(())
    }
}

enum Open {
    File(tokio::fs::File),
    Dir(Option<Vec<File>>),
}

struct SftpFs {
    storage: Arc<Storage>,
    handles: HashMap<String, Open>,
    next_handle: u64,
}

fn status(id: u32) -> Status {
    Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() }
}

fn io_status(e: io::Error) -> StatusCode {
    match e.kind() {
        io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn text(s: &SftpString) -> String {
    String::from_utf8_lossy(s.as_bytes()).into_owned()
}

impl SftpFs {
    fn within(&self, real: &Path) -> bool {
        self.storage.canonical.iter().any(|d| real.starts_with(d))
    }

    fn place(&self, path: &str) -> Place {
        let norm = normalize(path);
        let real = PathBuf::from(&norm);
        if self.within(&real) {
            // A symbolic link must not lead out: check the canonical path, or the parent's
            // for a path that does not exist yet.
            let check = match std::fs::canonicalize(&real) {
                Ok(c) => Some(c),
                Err(_) => real.parent().and_then(|p| std::fs::canonicalize(p).ok()),
            };
            return match check {
                Some(c) if self.within(&c) => Place::Inside(real),
                None => Place::Inside(real),
                Some(_) => Place::Outside,
            };
        }
        if self.storage.dirs().storage_dirs_under(&norm).is_empty() {
            Place::Outside
        } else {
            Place::Ancestor(norm)
        }
    }

    fn inside(&self, path: &str) -> Result<PathBuf, StatusCode> {
        match self.place(path) {
            Place::Inside(p) => Ok(p),
            _ => Err(StatusCode::PermissionDenied),
        }
    }

    /// `readAttributes`, with an ancestor borrowing its first storage dir's attributes.
    async fn attributes(&self, path: &str, follow: bool) -> Result<FileAttributes, StatusCode> {
        let real = match self.place(path) {
            Place::Inside(p) => p,
            Place::Ancestor(p) => {
                let dirs = self.storage.dirs();
                let first = dirs.storage_dirs_under(&p).first().map(|d| d.to_string_java());
                PathBuf::from(first.ok_or(StatusCode::NoSuchFile)?)
            }
            Place::Outside => return Err(StatusCode::PermissionDenied),
        };
        let meta =
            if follow { tokio::fs::metadata(&real).await } else { tokio::fs::symlink_metadata(&real).await };
        meta.map(|m| FileAttributes::from(&m)).map_err(io_status)
    }

    fn new_handle(&mut self, open: Open) -> String {
        self.next_handle += 1;
        let handle = self.next_handle.to_string();
        self.handles.insert(handle.clone(), open);
        handle
    }

    fn key(handle: &SftpHandle) -> String {
        String::from_utf8_lossy(handle.as_bytes()).into_owned()
    }
}

impl russh_sftp::server::Handler for SftpFs {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _version: u32, _ext: HashMap<String, String>) -> Result<Version, Self::Error> {
        Ok(Version::new())
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, Self::Error> {
        Ok(Name { id, files: vec![File::dummy(normalize(&text(&path)))] })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        Ok(Attrs { id, attrs: self.attributes(&text(&path), true).await? })
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        Ok(Attrs { id, attrs: self.attributes(&text(&path), false).await? })
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, Self::Error> {
        let path = normalize(&text(&path));
        let mut files = Vec::new();
        for name in [".", ".."] {
            let p = normalize(&format!("{path}/{name}"));
            if let Ok(attrs) = self.attributes(&p, true).await {
                files.push(File::new(name, attrs));
            }
        }
        match self.place(&path) {
            Place::Inside(real) => {
                let mut entries = tokio::fs::read_dir(&real).await.map_err(io_status)?;
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let meta = match tokio::fs::metadata(entry.path()).await {
                        Ok(m) => m,
                        Err(_) => match entry.metadata().await {
                            Ok(m) => m,
                            Err(_) => continue,
                        },
                    };
                    files.push(File::new(
                        entry.file_name().to_string_lossy().into_owned(),
                        FileAttributes::from(&meta),
                    ));
                }
            }
            Place::Ancestor(p) => {
                for child in self.storage.dirs().children_toward_storage(&p) {
                    let child = child.to_string_java();
                    if let Ok(attrs) = self.attributes(&child, true).await {
                        let name = child.rsplit('/').next().unwrap_or_default().to_string();
                        files.push(File::new(name, attrs));
                    }
                }
            }
            Place::Outside => return Err(StatusCode::PermissionDenied),
        }
        let handle = self.new_handle(Open::Dir(Some(files)));
        Ok(Handle { id, handle: handle.into() })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        match self.handles.get_mut(&Self::key(&handle)) {
            Some(Open::Dir(files)) => match files.take() {
                Some(files) if !files.is_empty() => Ok(Name { id, files }),
                _ => Err(StatusCode::Eof),
            },
            _ => Err(StatusCode::Failure),
        }
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        pflags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let real = self.inside(&text(&filename))?;
        let options: std::fs::OpenOptions = pflags.into();
        let file = tokio::fs::OpenOptions::from(options).open(&real).await.map_err(io_status)?;
        let handle = self.new_handle(Open::File(file));
        Ok(Handle { id, handle: handle.into() })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        match self.handles.remove(&Self::key(&handle)) {
            Some(Open::File(mut f)) => {
                f.flush().await.map_err(io_status)?;
                Ok(status(id))
            }
            Some(Open::Dir(_)) => Ok(status(id)),
            None => Err(StatusCode::Failure),
        }
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let Some(Open::File(f)) = self.handles.get_mut(&Self::key(&handle)) else {
            return Err(StatusCode::Failure);
        };
        f.seek(io::SeekFrom::Start(offset)).await.map_err(io_status)?;
        let mut data = vec![0u8; len.min(256 * 1024) as usize];
        let mut filled = 0;
        while filled < data.len() {
            let n = f.read(&mut data[filled..]).await.map_err(io_status)?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled == 0 {
            return Err(StatusCode::Eof);
        }
        data.truncate(filled);
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        let Some(Open::File(f)) = self.handles.get_mut(&Self::key(&handle)) else {
            return Err(StatusCode::Failure);
        };
        f.seek(io::SeekFrom::Start(offset)).await.map_err(io_status)?;
        f.write_all(&data).await.map_err(io_status)?;
        Ok(status(id))
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        match self.handles.get(&Self::key(&handle)) {
            Some(Open::File(f)) => {
                let meta = f.metadata().await.map_err(io_status)?;
                Ok(Attrs { id, attrs: FileAttributes::from(&meta) })
            }
            _ => Err(StatusCode::Failure),
        }
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: SftpString,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let real = self.inside(&text(&path))?;
        set_attributes(&real, &attrs).map_err(io_status)?;
        Ok(status(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let Some(Open::File(f)) = self.handles.get_mut(&Self::key(&handle)) else {
            return Err(StatusCode::Failure);
        };
        if let Some(size) = attrs.size {
            f.set_len(size).await.map_err(io_status)?;
        }
        let std_file = f.try_clone().await.map_err(io_status)?.into_std().await;
        apply_times_and_mode(&std_file, &attrs).map_err(io_status)?;
        Ok(status(id))
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Result<Status, Self::Error> {
        let real = self.inside(&text(&filename))?;
        tokio::fs::remove_file(real).await.map_err(io_status)?;
        Ok(status(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: SftpString,
        _attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let real = self.inside(&text(&path))?;
        tokio::fs::create_dir(real).await.map_err(io_status)?;
        Ok(status(id))
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Result<Status, Self::Error> {
        let real = self.inside(&text(&path))?;
        if self.storage.canonical.contains(&real) {
            return Err(StatusCode::PermissionDenied);
        }
        tokio::fs::remove_dir(real).await.map_err(io_status)?;
        Ok(status(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: SftpString,
        newpath: SftpString,
    ) -> Result<Status, Self::Error> {
        let from = self.inside(&text(&oldpath))?;
        let to = self.inside(&text(&newpath))?;
        if self.storage.canonical.contains(&from) {
            return Err(StatusCode::PermissionDenied);
        }
        tokio::fs::rename(from, to).await.map_err(io_status)?;
        Ok(status(id))
    }

    async fn readlink(&mut self, id: u32, path: SftpString) -> Result<Name, Self::Error> {
        let real = self.inside(&text(&path))?;
        let target = tokio::fs::read_link(real).await.map_err(io_status)?;
        Ok(Name { id, files: vec![File::dummy(target.to_string_lossy().into_owned())] })
    }
}

fn apply_times_and_mode(file: &std::fs::File, attrs: &FileAttributes) -> io::Result<()> {
    if let Some(mode) = attrs.permissions {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(mode & 0o7777))?;
    }
    let mut times = std::fs::FileTimes::new();
    let mut any = false;
    if let Some(a) = attrs.atime {
        times = times.set_accessed(UNIX_EPOCH + Duration::from_secs(a.into()));
        any = true;
    }
    if let Some(m) = attrs.mtime {
        times = times.set_modified(UNIX_EPOCH + Duration::from_secs(m.into()));
        any = true;
    }
    if any {
        file.set_times(times)?;
    }
    Ok(())
}

fn set_attributes(path: &Path, attrs: &FileAttributes) -> io::Result<()> {
    if let Some(size) = attrs.size {
        std::fs::OpenOptions::new().write(true).open(path)?.set_len(size)?;
    }
    apply_times_and_mode(&std::fs::File::open(path)?, attrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_and_paths() {
        let p = random_string(28);
        assert_eq!(p.len(), 28);
        assert!(p.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_eq!(normalize("."), "/");
        assert_eq!(normalize("a/../../b//c/"), "/b/c");
    }

    #[test]
    fn jail() {
        let root = std::env::temp_dir().join(format!("kdeconnect-rs-sftp-{}", std::process::id()));
        let shared = root.join("shared");
        std::fs::create_dir_all(shared.join("sub")).unwrap();
        std::fs::create_dir_all(root.join("secret")).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), shared.join("escape")).unwrap();
        let storage = Storage::new(std::slice::from_ref(&shared)).unwrap();
        let fs = SftpFs { storage: Arc::new(storage), handles: HashMap::new(), next_handle: 0 };
        let s = |p: &Path| p.to_string_lossy().into_owned();
        assert!(matches!(fs.place(&s(&shared.join("sub"))), Place::Inside(_)));
        assert!(matches!(fs.place(&s(&shared.join("new.txt"))), Place::Inside(_)));
        assert!(matches!(fs.place(&s(&shared.join("sub/../../secret"))), Place::Outside));
        assert!(matches!(fs.place(&s(&shared.join("escape"))), Place::Outside));
        assert!(matches!(fs.place(&s(&shared.join("escape/x"))), Place::Outside));
        assert!(matches!(fs.place("/"), Place::Ancestor(_)));
        assert!(matches!(fs.place(&s(&root)), Place::Ancestor(_)));
        assert!(matches!(fs.place("/etc/passwd"), Place::Outside));
        let _ = std::fs::remove_dir_all(root);
    }
}
