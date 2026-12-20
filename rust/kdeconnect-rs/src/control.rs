//! A control socket for a client that runs as a service (ADR-026): `--control PATH` listens on
//! a unix socket; each line a connection sends is one command, as on stdin, and the connection
//! receives every event line the client prints while it stays connected. `kdeconnect-rs ctl`
//! sends one command and prints what comes back.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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

/// The default socket: `$XDG_RUNTIME_DIR/kdeconnect-rs.sock`.
pub fn default_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("kdeconnect-rs.sock")
}

/// Listens on `path` (replacing a stale socket), readable and writable only by this user, and
/// sends the commands it reads to `commands`.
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

async fn serve(stream: UnixStream, commands: mpsc::UnboundedSender<Command>) {
    let (read, mut write) = stream.into_split();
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
    let mut lines = BufReader::new(read).lines();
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

/// `kdeconnect-rs ctl [--control PATH] <command...>`: sends one command and prints the lines
/// that come back until none has come for `quiet`.
pub async fn ctl(path: &Path, command: &str, quiet: Duration) -> std::io::Result<()> {
    let stream = UnixStream::connect(path).await?;
    let (read, mut write) = stream.into_split();
    write.write_all(format!("{command}\n").as_bytes()).await?;
    let mut lines = BufReader::new(read).lines();
    while let Ok(Ok(Some(line))) = tokio::time::timeout(quiet, lines.next_line()).await {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn commands_in_events_out() {
        let path = std::env::temp_dir().join(format!("kdeconnect-rs-test-{}.sock", std::process::id()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        listen(&path, tx).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        let stream = UnixStream::connect(&path).await.unwrap();
        let (read, mut write) = stream.into_split();
        write.write_all(b"devices\npair\nclip hi\n").await.unwrap();
        assert!(matches!(rx.recv().await, Some(Command::Devices)));
        assert!(matches!(rx.recv().await, Some(Command::Clip(t)) if t == "hi"));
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

#[cfg(test)]
mod one_line_tests {
    use super::*;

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
