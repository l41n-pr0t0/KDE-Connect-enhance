//! Port of `SharePlugin` with `CompositeUploadFileJob` and `CompositeReceiveFileJob` reduced to
//! a client without notifications: text, URLs and files both ways. Which branch a packet takes,
//! the batch rule and the received file's name are in `klink_protocol::share`.

use crate::failure::Failure;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use klink_protocol::share::{
    self, KEY_NUMBER_OF_FILES, KEY_TOTAL_PAYLOAD_SIZE, Kind, PACKET_TYPE_SHARE_REQUEST,
    PACKET_TYPE_SHARE_REQUEST_UPDATE,
};
use klink_protocol::{NetworkPacket, Payload};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::lan::Link;

pub fn text_packet(text: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST);
    np.set_string("text", text);
    np
}

pub fn url_packet(url: &str) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST);
    np.set_string("url", url);
    np
}

fn millis(t: SystemTime) -> Option<i64> {
    t.duration_since(UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_millis()).ok())
}

/// `FilesHelper.uriToNetworkPacket` for a `file://` path: name, last modified time and a
/// payload of the file's length.
async fn file_packet(path: &Path) -> io::Result<(NetworkPacket, tokio::fs::File)> {
    let file = tokio::fs::File::open(path).await?;
    let meta = file.metadata().await?;
    let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST);
    if let Some(name) = path.file_name() {
        np.set_string("filename", &name.to_string_lossy());
    }
    if let Some(ms) = meta.modified().ok().and_then(millis) {
        np.set_long("lastModified", ms);
    }
    np.payload = Some(Payload { payload_size: i64::try_from(meta.len()).unwrap_or(-1) });
    Ok((np, file))
}

/// `CompositeUploadFileJob`: one per device while it runs. Files are sent one by one, each
/// packet carrying the batch totals as they stand, and the next only once the previous payload
/// went through. Files added while it runs join it, announced by a `share.request.update`.
pub struct UploadJob {
    queue: VecDeque<(NetworkPacket, tokio::fs::File)>,
    total_num_files: i32,
    total_payload_size: i64,
    is_running: bool,
}

impl UploadJob {
    pub fn new() -> Self {
        UploadJob { queue: VecDeque::new(), total_num_files: 0, total_payload_size: 0, is_running: false }
    }

    /// `addNetworkPackets` for files on disk; a file that cannot be read is left out, as
    /// `uriToNetworkPacket` returning null is, and `sent` is told.
    async fn add_files(&mut self, link: &Link, paths: Vec<PathBuf>, sent: &impl Fn(Result<String, (String, Failure)>)) {
        let mut added = false;
        for (path, folder) in paths.iter().flat_map(|p| expand(p)) {
            match file_packet(&path).await {
                Ok((mut np, file)) => {
                    if !folder.is_empty() {
                        np.set_string("relativePath", &folder);
                    }
                    self.total_num_files += 1;
                    if np.payload_size() >= 0 {
                        self.total_payload_size += np.payload_size();
                    }
                    self.queue.push_back((np, file));
                    added = true;
                }
                Err(e) => {
                    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                    sent(Err((name, Failure::new("unreadable", e))));
                }
            }
        }
        if added && self.is_running {
            let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST_UPDATE);
            np.set_int(KEY_NUMBER_OF_FILES, self.total_num_files);
            np.set_long(KEY_TOTAL_PAYLOAD_SIZE, self.total_payload_size);
            link.send(&np);
        }
    }

    /// `run`, taking new files from `more` between payloads. `sent` is told about each file.
    pub async fn run(
        mut self,
        link: Link,
        first: Vec<PathBuf>,
        mut more: mpsc::UnboundedReceiver<Vec<PathBuf>>,
        sent: impl Fn(Result<String, (String, Failure)>),
    ) {
        self.add_files(&link, first, &sent).await;
        self.is_running = true;
        loop {
            while let Ok(paths) = more.try_recv() {
                self.add_files(&link, paths, &sent).await;
            }
            let Some((mut np, file)) = self.queue.pop_front() else {
                // `finished`: refuse new files, but keep any that raced in.
                more.close();
                let mut late = false;
                while let Ok(paths) = more.try_recv() {
                    self.add_files(&link, paths, &sent).await;
                    late = true;
                }
                if late && !self.queue.is_empty() {
                    continue;
                }
                return;
            };
            let name = np.get_string("filename", "");
            np.set_int(KEY_NUMBER_OF_FILES, self.total_num_files);
            np.set_long(KEY_TOTAL_PAYLOAD_SIZE, self.total_payload_size);
            match link.send_with_payload(np, file).await {
                Ok(Ok(())) => sent(Ok(name)),
                result => {
                    let e = match result {
                        Ok(Err(e)) => e,
                        _ => "link closed".to_string(),
                    };
                    let e = Failure::new("connection-lost", e);
                    sent(Err((name, e.clone())));
                    // "Sending packet failed": the job stops. Say so for every file still
                    // waiting, so none is dropped silently.
                    more.close();
                    while let Ok(paths) = more.try_recv() {
                        for (path, _) in paths.iter().flat_map(|p| expand(p)) {
                            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                            sent(Err((name, e.clone())));
                        }
                    }
                    for (np, _) in self.queue.drain(..) {
                        sent(Err((np.get_string("filename", ""), e.clone())));
                    }
                    return;
                }
            }
        }
    }
}

/// A file stays itself; a folder becomes every file under it, each with the folder it sits in
/// (from the shared folder's own name down) as its `relativePath` (ADR-037), so the receiver
/// rebuilds the tree.
fn expand(path: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, folder: &str, out: &mut Vec<(PathBuf, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                walk(&p, &format!("{folder}/{name}"), out);
            } else if p.is_file() {
                out.push((p, folder.to_string()));
            }
        }
    }
    if !path.is_dir() {
        return vec![(path.to_path_buf(), String::new())];
    }
    let mut out = Vec::new();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    walk(path, &name, &mut out);
    out
}

impl Default for UploadJob {
    fn default() -> Self {
        Self::new()
    }
}

/// What `onPacketReceived` does with a share packet that is not a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// The text goes to the clipboard.
    Text(String),
    /// The URL is opened.
    Url(String),
    /// `share.request.update`: new totals for the running batch.
    Update {
        number_of_files: i32,
        total_payload_size: i64,
    },
    File,
    Nothing,
}

pub fn classify(np: &NetworkPacket) -> Received {
    match share::received_kind(np) {
        Kind::Update => Received::Update {
            number_of_files: np.get_int(KEY_NUMBER_OF_FILES, -1),
            total_payload_size: np.get_long(KEY_TOTAL_PAYLOAD_SIZE, -1),
        },
        Kind::File => Received::File,
        Kind::Text => Received::Text(np.get_string("text", "")),
        Kind::Url => Received::Url(np.get_string("url", "")),
        Kind::Nothing => Received::Nothing,
    }
}

/// `receiveFile`'s read loop. KDE Connect desktop closes the payload socket without a TLS
/// close_notify, which the JVM reads as the end of the stream; rustls reports it as an
/// unexpected EOF, so that ends the stream here too. The size check catches a short payload.
pub(crate) async fn copy_until_closed<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    input: &mut R,
    out: &mut W,
) -> io::Result<u64> {
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = match input.read(&mut buf).await {
            Ok(0) => return Ok(total),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(total),
            Err(e) => return Err(e),
        };
        out.write_all(&buf[..n]).await?;
        total += n as u64;
    }
}

/// `CompositeReceiveFileJob` for one file: pick a free name in `dir`, write the payload, check
/// its size, then set the modification time. A failed file is deleted.
pub async fn receive_file(
    mut np: NetworkPacket,
    payload: Option<Box<dyn AsyncRead + Send + Unpin>>,
    dir: &Path,
) -> Result<(PathBuf, u64), Failure> {
    let _can_add_to_batch = share::receive_file_batch(&mut np);
    let now = millis(SystemTime::now()).unwrap_or(0);
    let filename = np.get_string("filename", &now.to_string());
    let dir = &dir.join(folder_of(&np.get_string("relativePath", "")));
    tokio::fs::create_dir_all(dir).await.map_err(|e| Failure::saving(&e, "cannot-save"))?;
    let mut existing = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await.map_err(|e| Failure::saving(&e, "cannot-save"))?;
    while let Ok(Some(entry)) = entries.next_entry().await {
        existing.push(entry.file_name().to_string_lossy().into_owned());
    }
    let name = share::find_valid_non_existing_file_name(&existing, &filename);
    let path = dir.join(&name);
    let result = async {
        let mut out = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
            .map_err(|e| Failure::saving(&e, "cannot-save"))?;
        let received = if np.has_payload() {
            let mut input = payload.ok_or(Failure::fixed("connection-lost", "Payload InputStream is null"))?;
            let n = copy_until_closed(&mut input, &mut out)
                .await
                .map_err(|e| Failure::saving(&e, "connection-lost"))?;
            out.flush().await.map_err(|e| Failure::saving(&e, "cannot-save"))?;
            n
        } else {
            0
        };
        let size = np.payload_size();
        if size >= 0 && i64::try_from(received).unwrap_or(i64::MAX) < size {
            return Err(Failure::new(
                "incomplete",
                format!("Size mismatch: received:{received} bytes, expected: {size} bytes"),
            ));
        }
        if np.has("lastModified") {
            let ms = np.get_long("lastModified", -1);
            if let Ok(ms) = u64::try_from(ms) {
                let file = out.into_std().await;
                let _ = file.set_modified(UNIX_EPOCH + std::time::Duration::from_millis(ms));
            }
        }
        Ok(received)
    }
    .await;
    match result {
        Ok(n) => Ok((path, n)),
        Err(e) => {
            let _ = tokio::fs::remove_file(&path).await;
            Err(e)
        }
    }
}

/// Knit's `relativePath` (ADR-037): the folder a shared file came from, such as
/// `Trip/day1`, rebuilt under the download folder. Each part is made a valid file name, and
/// empty, `.` and `..` parts are dropped, so it can never leave the download folder.
fn folder_of(relative: &str) -> PathBuf {
    relative
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .map(|part| share::find_valid_non_existing_file_name(&[], part))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_expands_with_relative_paths() {
        let root = std::env::temp_dir().join(format!("klink-expand-{}", std::process::id()));
        let trip = root.join("Trip");
        std::fs::create_dir_all(trip.join("day1")).unwrap();
        std::fs::write(trip.join("a.jpg"), b"a").unwrap();
        std::fs::write(trip.join("day1/b.jpg"), b"b").unwrap();
        let got: Vec<(String, String)> = expand(&trip)
            .into_iter()
            .map(|(p, f)| (p.file_name().unwrap().to_string_lossy().into_owned(), f))
            .collect();
        assert_eq!(got, [("a.jpg".into(), "Trip".into()), ("b.jpg".into(), "Trip/day1".into())]);
        assert_eq!(expand(&trip.join("a.jpg")), [(trip.join("a.jpg"), String::new())]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn packets_and_kinds() {
        assert_eq!(classify(&text_packet("hi")), Received::Text("hi".into()));
        assert_eq!(classify(&url_packet("https://kde.org")), Received::Url("https://kde.org".into()));
        let np = NetworkPacket::unserialize(
            r#"{"id":1,"type":"kdeconnect.share.request.update","body":{"numberOfFiles":3,"totalPayloadSize":99}}"#,
        )
        .unwrap();
        assert_eq!(classify(&np), Received::Update { number_of_files: 3, total_payload_size: 99 });
    }

    #[tokio::test]
    async fn receives_files_with_free_names_and_checks_size() {
        let dir = std::env::temp_dir().join(format!("klink-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let packet = |name: &str, size: i64| {
            let mut np = NetworkPacket::new(PACKET_TYPE_SHARE_REQUEST);
            np.set_string("filename", name);
            np.set_long("lastModified", 1_000_000_000_000);
            np.payload = Some(Payload { payload_size: size });
            np
        };
        let data: &'static [u8] = b"hello";
        let (p, n) = receive_file(packet("../a:b.txt", 5), Some(Box::new(data)), &dir).await.unwrap();
        assert_eq!((p.file_name().unwrap().to_str().unwrap(), n), ("a_b.txt", 5));
        let modified = std::fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(millis(modified), Some(1_000_000_000_000));
        let (p, _) = receive_file(packet("a:b.txt", 5), Some(Box::new(data)), &dir).await.unwrap();
        assert_eq!(p.file_name().unwrap(), "a_b (1).txt");
        let err = receive_file(packet("short.bin", 9), Some(Box::new(data)), &dir).await.unwrap_err();
        assert_eq!(err, Failure::new("incomplete", "Size mismatch: received:5 bytes, expected: 9 bytes"));
        assert!(!dir.join("short.bin").exists());
        let mut np = packet("c.txt", 5);
        np.set_string("relativePath", "../Trip/./day:1/");
        let (p, _) = receive_file(np, Some(Box::new(data)), &dir).await.unwrap();
        assert_eq!(p, dir.join("Trip").join("day_1").join("c.txt"));
        assert_eq!(folder_of("/etc/../..\\x"), PathBuf::from("etc").join("x"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
