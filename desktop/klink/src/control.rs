//! A control socket for a client that runs as a service (ADR-026): `--control PATH` listens on
//! a unix socket; each line a connection sends is one command, as on stdin, and the connection
//! receives every event line the client prints while it stays connected. `klink ctl`
//! sends one command and prints what comes back.
//!
//! On Windows it is loopback TCP: `PATH` is a file with the port and a token, which a client
//! sends as its first line.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, mpsc};

use crate::core::Command;

fn events() -> &'static broadcast::Sender<String> {
    static TX: OnceLock<broadcast::Sender<String>> = OnceLock::new();
    TX.get_or_init(|| broadcast::channel(1024).0)
}

/// Hands an event line to every connected control client.
pub fn publish(line: &str) {
    let _ = events().send(line.to_string());
}

/// The default socket: `$XDG_RUNTIME_DIR/klink.sock`; on Windows the file with the port and
/// token, `%LOCALAPPDATA%\\klink\\control`.
#[cfg(windows)]
pub fn default_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join(r"klink\control")
}

#[cfg(unix)]
pub fn default_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("klink.sock")
}

/// The lock of the one service on `path`, held for as long as the file is; `None` while another
/// service has it. Two services would share the network ports, and a device could be connected to
/// the one that no window talks to.
pub fn only_one(path: &Path) -> std::io::Result<Option<std::fs::File>> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let file = std::fs::File::create(path.with_extension("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Listens on `path` (replacing a stale socket), readable and writable only by this user, and
/// sends the commands it reads to `commands`.
#[cfg(unix)]
pub fn listen(path: &Path, commands: mpsc::UnboundedSender<Command>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, commands.clone()));
        }
    });
    Ok(())
}

#[cfg(windows)]
pub fn listen(path: &Path, commands: mpsc::UnboundedSender<Command>) -> std::io::Result<()> {
    // Loopback TCP: a std named pipe serialises reads and writes on one handle, which the
    // window (no unsafe code) cannot avoid. Any local account can connect, so the first line
    // must be the token from `path`, which only this user can read (their profile's ACL).
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let token = crate::sftp::random_string(48);
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    std::fs::write(path, format!("{} {token}\n", listener.local_addr()?.port()))?;
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (commands, token) = (commands.clone(), token.clone());
            tokio::spawn(async move {
                let (read, write) = stream.into_split();
                let mut read = BufReader::new(read);
                let mut first = String::new();
                let ok = tokio::time::timeout(Duration::from_secs(5), read.read_line(&mut first)).await;
                if matches!(ok, Ok(Ok(_))) && first.trim() == token {
                    serve_split(read, write, commands).await;
                }
            });
        }
    });
    Ok(())
}

#[cfg(unix)]
async fn serve(stream: UnixStream, commands: mpsc::UnboundedSender<Command>) {
    let (read, write) = stream.into_split();
    serve_split(BufReader::new(read), write, commands).await
}

async fn serve_split(
    read: impl tokio::io::AsyncBufRead + Unpin,
    mut write: impl AsyncWrite + Unpin + Send + 'static,
    commands: mpsc::UnboundedSender<Command>,
) {
    let mut rx = events().subscribe();
    let (reply_tx, mut reply_rx) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        loop {
            let line = tokio::select! {
                Some(line) = reply_rx.recv() => line,
                event = rx.recv() => match event {
                    Ok(line) => line,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
                else => break,
            };
            if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                break;
            }
        }
    });
    let mut lines = read.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        match Command::parse(&line) {
            Ok(c) => {
                if commands.send(c).is_err() {
                    break;
                }
            }
            Err(e) if e.is_empty() => {}
            Err(e) => {
                let _ = reply_tx.send(format!("error {e}"));
            }
        }
    }
    // The peer closed its side: keep writing for a moment so `ctl` gets the reply, then stop.
    tokio::time::sleep(Duration::from_secs(2)).await;
    writer.abort();
}

/// Joins `ctl`'s words into the one line the socket reads. Text that may hold line breaks (a
/// clipboard, shared text) goes as a JSON string, which the client decodes; any other line
/// break would start a second command, so it becomes a space.
pub fn one_line(words: &[String]) -> String {
    match words {
        [w, text @ ..] if w == "clip" => format!("clip {}", crate::more::json(&text.join(" "))),
        [w, dev, text @ ..] if w == "share-text" => {
            format!("share-text {dev} {}", crate::more::json(&text.join(" ")))
        }
        _ => words.join(" ").replace(['\n', '\r'], " "),
    }
}

/// Text a command carries as [one_line] sends it: a JSON string, or as typed.
pub fn text_arg(s: &str) -> String {
    if s.starts_with('"') {
        serde_json::from_str::<String>(s).unwrap_or_else(|_| s.to_string())
    } else {
        s.to_string()
    }
}

/// `klink ctl [--control PATH] <command...>`: sends one command and prints the lines
/// that come back until none has come for `quiet`.
pub async fn ctl(path: &Path, command: &str, quiet: Duration) -> std::io::Result<()> {
    #[cfg(unix)]
    let (read, mut write) = UnixStream::connect(path).await?.into_split();
    #[cfg(unix)]
    write.write_all(format!("{command}\n").as_bytes()).await?;
    #[cfg(windows)]
    let (read, _write) = {
        let text = std::fs::read_to_string(path)?;
        let (port, token) = text.trim().split_once(' ').ok_or_else(|| std::io::Error::other("bad control file"))?;
        let port: u16 = port.parse().map_err(std::io::Error::other)?;
        let (read, mut write) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?.into_split();
        write.write_all(format!("{token}\n{command}\n").as_bytes()).await?;
        (read, write)
    };
    ctl_read(read, quiet).await
}

async fn ctl_read(read: impl AsyncRead + Unpin, quiet: Duration) -> std::io::Result<()> {
    let mut lines = BufReader::new(read).lines();
    while let Ok(Ok(Some(line))) = tokio::time::timeout(quiet, lines.next_line()).await {
        // Not println, which panics when the reader is gone (`knit help | head`).
        if writeln!(std::io::stdout(), "{line}").is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn commands_in_events_out() {
        let path = std::env::temp_dir().join(format!("klink-test-{}.sock", std::process::id()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        listen(&path, tx).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        let stream = UnixStream::connect(&path).await.unwrap();
        let (read, mut write) = stream.into_split();
        write.write_all(b"devices\npair\nclip hi\n").await.unwrap();
        assert!(matches!(rx.recv().await, Some(Command::Devices)));
        assert!(matches!(rx.recv().await, Some(Command::Clip(t, _)) if t == "hi"));
        let mut lines = BufReader::new(read).lines();
        let mut next =
            async || tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.unwrap().unwrap();
        // A malformed command is answered on its own connection.
        assert_eq!(next().await.as_deref(), Some("error usage: pair <device>"));
        publish("paired abc");
        assert_eq!(next().await.as_deref(), Some("paired abc"));
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[tokio::test]
    async fn only_the_token_holder_gets_in() {
        let path = std::env::temp_dir().join(format!("klink-test-{}.control", std::process::id()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        listen(&path, tx).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let (port, token) = text.trim().split_once(' ').unwrap();
        let port: u16 = port.parse().unwrap();

        let mut wrong = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        wrong.write_all(b"guess\ndevices\n").await.unwrap();
        let mut right = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        right.write_all(format!("{token}\nclip hi\n").as_bytes()).await.unwrap();
        assert!(matches!(rx.recv().await, Some(Command::Clip(t, _)) if t == "hi"));
        let late = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await;
        assert!(late.is_err(), "the wrong token's command got through");
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod one_line_tests {
    use super::*;

    #[test]
    fn a_second_service_does_not_start() {
        let path = std::env::temp_dir().join(format!("klink-one-{}", std::process::id())).join("control");
        let first = only_one(&path).unwrap();
        assert!(first.is_some());
        assert!(only_one(&path).unwrap().is_none());
        drop(first);
        assert!(only_one(&path).unwrap().is_some());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    fn w(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn clipboard_with_line_breaks_stays_one_command() {
        let line = one_line(&w(&["clip", "first\nunpair abc"]));
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(text_arg(line.strip_prefix("clip ").unwrap()), "first\nunpair abc");
        let line = one_line(&w(&["share-text", "abc", "a\nb"]));
        assert_eq!(line, "share-text abc \"a\\nb\"");
        assert_eq!(one_line(&w(&["ping", "abc", "hi\nthere"])), "ping abc hi there");
        assert_eq!(text_arg("plain text"), "plain text");
    }
}
