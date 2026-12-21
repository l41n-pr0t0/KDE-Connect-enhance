//! The Rust port of `src/main/kotlin/org/kde/kdeconnect/sftpapi/`: the SFTP plugin's packets,
//! the server's password check and `NativeStorageFileSystemFactory`'s storage-dir path logic,
//! with their facade `SftpApi.kt`.

#![forbid(unsafe_code)]

use api_rs::port::NetworkPacket;

pub mod sftp {
    use super::NetworkPacket;
    use sha2::{Digest, Sha256};

    pub const PACKET_TYPE_SFTP: &str = "kdeconnect.sftp";
    pub const PACKET_TYPE_SFTP_REQUEST: &str = "kdeconnect.sftp.request";
    pub const USER: &str = "kdeconnect";

    pub fn wants_browsing(np: &NetworkPacket) -> bool {
        np.get_boolean("startBrowsing", false)
    }

    pub fn server_stopped_packet() -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        np.set_boolean("serverRunning", false);
        np
    }

    pub fn error_packet(message: &str) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        np.set_string("errorMessage", message);
        np
    }

    pub fn server_packet(
        local_ip: &str,
        port: i32,
        user: &str,
        password: &str,
        paths: &[String],
        path_names: &[String],
    ) -> NetworkPacket {
        let mut np = NetworkPacket::new(PACKET_TYPE_SFTP);
        np.set_string("ip", local_ip);
        np.set_int("port", port);
        np.set_string("user", user);
        np.set_string("password", password);
        np.set_string("path", if paths.len() == 1 { &paths[0] } else { "/" });
        if !paths.is_empty() {
            np.set_string_list("multiPaths", paths);
            np.set_string_list("pathNames", path_names);
        }
        np
    }

    /// `SimplePasswordAuthenticator`: the password is kept as its SHA-256 and compared in
    /// constant time.
    pub struct PasswordAuthenticator {
        password_hash: Vec<u8>,
    }

    impl PasswordAuthenticator {
        pub fn new(password: &str) -> Self {
            PasswordAuthenticator {
                password_hash: Sha256::digest(password.as_bytes()).to_vec(),
            }
        }

        pub fn authenticate(&self, user: &str, password: &str) -> bool {
            let received = Sha256::digest(password.as_bytes());
            user == USER && constant_time_compare(&self.password_hash, &received)
        }
    }

    pub fn constant_time_compare(a: &[u8], b: &[u8]) -> bool {
        if a.len() != b.len() {
            return false;
        }
        a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }

    /// A `java.nio.file.Path` on Unix: absolute or not, and its names, as `Path.of` leaves them
    /// (repeated and trailing slashes dropped, `.` and `..` kept).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct JPath {
        pub absolute: bool,
        pub names: Vec<String>,
    }

    impl JPath {
        pub fn of(s: &str) -> JPath {
            JPath {
                absolute: s.starts_with('/'),
                names: s
                    .split('/')
                    .filter(|n| !n.is_empty())
                    .map(str::to_string)
                    .collect(),
            }
        }

        /// `toAbsolutePath`: resolved against the working directory (`user.dir`).
        pub fn to_absolute(&self, cwd: &JPath) -> JPath {
            if self.absolute {
                self.clone()
            } else {
                cwd.resolve_path(self)
            }
        }

        fn resolve_path(&self, other: &JPath) -> JPath {
            if other.absolute {
                return other.clone();
            }
            let mut names = self.names.clone();
            names.extend(other.names.iter().cloned());
            JPath {
                absolute: self.absolute,
                names,
            }
        }

        pub fn resolve(&self, name: &str) -> JPath {
            self.resolve_path(&JPath::of(name))
        }

        /// `normalize` for an absolute path: `.` goes, `..` takes the previous name, and a `..`
        /// at the root is dropped.
        pub fn normalize(&self) -> JPath {
            let mut names: Vec<String> = Vec::new();
            for n in &self.names {
                match n.as_str() {
                    "." => {}
                    ".." => {
                        if names.last().is_some_and(|l| l != "..") {
                            names.pop();
                        } else if !self.absolute {
                            names.push(n.clone());
                        }
                    }
                    _ => names.push(n.clone()),
                }
            }
            JPath {
                absolute: self.absolute,
                names,
            }
        }

        pub fn starts_with(&self, other: &JPath) -> bool {
            self.absolute == other.absolute
                && other.names.len() <= self.names.len()
                && self.names.iter().zip(&other.names).all(|(a, b)| a == b)
        }

        pub fn to_string_java(&self) -> String {
            let joined = self.names.join("/");
            if self.absolute {
                format!("/{joined}")
            } else {
                joined
            }
        }
    }

    /// `NativeStorageFileSystemFactory`'s view of the storage dirs.
    pub struct StorageDirs {
        pub storage_dirs: Vec<JPath>,
        cwd: JPath,
    }

    impl StorageDirs {
        pub fn new(dirs: &[String], cwd: &str) -> Self {
            let cwd = JPath::of(cwd);
            StorageDirs {
                storage_dirs: dirs
                    .iter()
                    .map(|d| JPath::of(d).to_absolute(&cwd).normalize())
                    .collect(),
                cwd,
            }
        }

        /// The storage dirs that are strict descendants of `path`.
        pub fn storage_dirs_under(&self, path: &str) -> Vec<&JPath> {
            let native = JPath::of(
                &JPath::of(path)
                    .to_absolute(&self.cwd)
                    .normalize()
                    .to_string_java(),
            );
            self.storage_dirs
                .iter()
                .filter(|d| d.names.len() > native.names.len() && d.starts_with(&native))
                .collect()
        }

        /// `newDirectoryStream`'s fallback: the entries leading from `dir` towards the storage dirs.
        pub fn children_toward_storage(&self, dir: &str) -> Vec<JPath> {
            let depth = JPath::of(dir)
                .to_absolute(&self.cwd)
                .normalize()
                .names
                .len();
            let mut names: Vec<&str> = Vec::new();
            for d in self.storage_dirs_under(dir) {
                let n = d.names[depth].as_str();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            let base = JPath::of(dir);
            names.into_iter().map(|n| base.resolve(n)).collect()
        }
    }
}

fn parse(line: &str) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(line).map_err(|e| e.to_string())
}

fn wire(np: &NetworkPacket) -> Result<String, String> {
    np.serialize_with_id(0).map_err(|e| e.to_string())
}

/// The facade's `storage`: every path must be absolute.
fn storage(storage_dirs: &[String], path: &str) -> Result<sftp::StorageDirs, String> {
    if storage_dirs
        .iter()
        .map(String::as_str)
        .chain([path])
        .any(|p| !p.starts_with('/'))
    {
        return Err("IllegalArgumentException: relative path".into());
    }
    Ok(sftp::StorageDirs::new(storage_dirs, "/"))
}

/// Port of `wantsBrowsing` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:14`).
pub fn wants_browsing(line: String) -> Result<bool, String> {
    Ok(sftp::wants_browsing(&parse(&line)?))
}

/// Port of `serverStoppedPacket` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:16`).
pub fn server_stopped_packet() -> Result<String, String> {
    wire(&sftp::server_stopped_packet())
}

/// Port of `errorPacket` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:18`).
pub fn error_packet(message: String) -> Result<String, String> {
    wire(&sftp::error_packet(&message))
}

/// Port of `serverPacket` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:20`).
pub fn server_packet(
    local_ip: String,
    port: i64,
    user: String,
    password: String,
    paths: Vec<String>,
    path_names: Vec<String>,
) -> Result<String, String> {
    let port = i32::try_from(port).map_err(|e| e.to_string())?;
    wire(&sftp::server_packet(
        &local_ip,
        port,
        &user,
        &password,
        &paths,
        &path_names,
    ))
}

/// Port of `passwordAccepted` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:30`).
pub fn password_accepted(password: String, user: String, attempt: String) -> Result<bool, String> {
    Ok(sftp::PasswordAuthenticator::new(&password).authenticate(&user, &attempt))
}

/// Port of `storageDirsUnder` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:36`).
pub fn storage_dirs_under(storage_dirs: Vec<String>, path: String) -> Result<Vec<String>, String> {
    let dirs = storage(&storage_dirs, &path)?;
    Ok(dirs
        .storage_dirs_under(&path)
        .into_iter()
        .map(|p| p.to_string_java())
        .collect())
}

/// Port of `childrenTowardStorage` (`src/main/kotlin/org/kde/kdeconnect/sftpapi/SftpApi.kt:39`).
pub fn children_toward_storage(
    storage_dirs: Vec<String>,
    dir: String,
) -> Result<Vec<String>, String> {
    let dirs = storage(&storage_dirs, &dir)?;
    Ok(dirs
        .children_toward_storage(&dir)
        .iter()
        .map(|p| p.to_string_java())
        .collect())
}
