//! The Rust port of `src/main/kotlin/org/kde/kdeconnect/shareapi/`: `FilesHelper`'s file name
//! cleaning and the share plugin's receive decisions, with their facade `ShareApi.kt`.

#![forbid(unsafe_code)]

use api_rs::port::NetworkPacket;

pub mod share {
    use super::NetworkPacket;

    pub const PACKET_TYPE_SHARE_REQUEST: &str = "kdeconnect.share.request";
    pub const PACKET_TYPE_SHARE_REQUEST_UPDATE: &str = "kdeconnect.share.request.update";
    pub const KEY_NUMBER_OF_FILES: &str = "numberOfFiles";
    pub const KEY_TOTAL_PAYLOAD_SIZE: &str = "totalPayloadSize";

    /// The branch `SharePlugin.onPacketReceived` takes.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        Update,
        File,
        Text,
        Url,
        Nothing,
    }

    impl Kind {
        pub fn name(self) -> &'static str {
            match self {
                Kind::Update => "update",
                Kind::File => "file",
                Kind::Text => "text",
                Kind::Url => "url",
                Kind::Nothing => "nothing",
            }
        }
    }

    pub fn received_kind(np: &NetworkPacket) -> Kind {
        if np.r#type == PACKET_TYPE_SHARE_REQUEST_UPDATE {
            Kind::Update
        } else if np.has("filename") {
            Kind::File
        } else if np.has("text") {
            Kind::Text
        } else if np.has("url") {
            Kind::Url
        } else {
            Kind::Nothing
        }
    }

    /// `receiveFile` before its job: whether the file may join the running batch. A packet
    /// without totals gets one file and its own payload size.
    pub fn receive_file_batch(np: &mut NetworkPacket) -> bool {
        let has_number_of_files = np.has(KEY_NUMBER_OF_FILES);
        let is_open = np.get_boolean("open", false);
        let can_add_to_batch = has_number_of_files && !is_open;
        if !has_number_of_files {
            np.set_int(KEY_NUMBER_OF_FILES, 1);
            let size = np.payload_size();
            np.set_long(KEY_TOTAL_PAYLOAD_SIZE, size);
        }
        can_add_to_batch
    }

    /// Java's `String.getBytes(UTF_8)` length: a lone surrogate becomes one `?` byte.
    fn utf8_len(s: &[u16]) -> usize {
        char::decode_utf16(s.iter().copied())
            .map(|c| c.map_or(1, char::len_utf8))
            .sum()
    }

    fn is_valid_fat_filename_char(c: u16) -> bool {
        if c <= 0x1f || c == 0x7f {
            return false;
        }
        !matches!(
            char::from_u32(u32::from(c)),
            Some('"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|')
        )
    }

    /// `trimFilename`: drop UTF-16 units from the middle until the name fits, then mark the cut.
    fn trim_filename(res: &mut Vec<u16>, max_bytes: usize) {
        if utf8_len(res) > max_bytes {
            let max_bytes = max_bytes - 3;
            while utf8_len(res) > max_bytes {
                res.remove(res.len() / 2);
            }
            let at = res.len() / 2;
            res.splice(at..at, "...".encode_utf16());
        }
    }

    fn build_valid_fat_filename(name: &[u16]) -> Vec<u16> {
        let mut res: Vec<u16> = name
            .iter()
            .map(|&c| {
                if is_valid_fat_filename_char(c) {
                    c
                } else {
                    u16::from(b'_')
                }
            })
            .collect();
        // Even though vfat allows 255 UCS-2 chars, we might eventually write to ext4 through a
        // FUSE layer, so use that limit.
        trim_filename(&mut res, 255);
        res
    }

    /// `java.io.File(path).name` on Unix: the last component once repeated and trailing
    /// slashes are gone.
    fn file_name(path: &[u16]) -> &[u16] {
        let slash = u16::from(b'/');
        let end = path.iter().rposition(|&c| c != slash).map_or(0, |i| i + 1);
        let path = &path[..end];
        match path.iter().rposition(|&c| c == slash) {
            Some(i) => &path[i + 1..],
            None => path,
        }
    }

    /// `FilesHelper.findValidNonExistingFileName`, with the folder given by its file names.
    pub fn find_valid_non_existing_file_name(existing_names: &[String], filename: &str) -> String {
        let dot = u16::from(b'.');
        let mut filename: Vec<u16> = filename.encode_utf16().collect();
        while filename.last() == Some(&dot) {
            filename.pop();
        }
        if filename.is_empty() {
            filename = "bad_name_file".encode_utf16().collect();
        }
        let name = file_name(&filename);
        let (base_name, ext) = match name.iter().rposition(|&c| c == dot) {
            Some(i) => (&name[..i], &name[i + 1..]),
            None => (name, &name[..0]),
        };
        let mut num = 0u64;
        loop {
            let mut candidate = base_name.to_vec();
            if num != 0 {
                candidate.extend(format!(" ({num})").encode_utf16());
            }
            if !ext.is_empty() {
                candidate.push(dot);
                candidate.extend_from_slice(ext);
            }
            let valid = String::from_utf16_lossy(&build_valid_fat_filename(&candidate));
            num += 1;
            if !existing_names.contains(&valid) {
                return valid;
            }
        }
    }
}

fn parse(line: &str) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(line).map_err(|e| e.to_string())
}

/// Port of `validFileName` (`src/main/kotlin/org/kde/kdeconnect/shareapi/ShareApi.kt:13`).
pub fn valid_file_name(filename: String, existing_names: Vec<String>) -> Result<String, String> {
    Ok(share::find_valid_non_existing_file_name(
        &existing_names,
        &filename,
    ))
}

/// Port of `shareKind` (`src/main/kotlin/org/kde/kdeconnect/shareapi/ShareApi.kt:16`).
pub fn share_kind(line: String) -> Result<String, String> {
    Ok(share::received_kind(&parse(&line)?).name().to_string())
}

/// Port of `receiveFileBatch` (`src/main/kotlin/org/kde/kdeconnect/shareapi/ShareApi.kt:19`).
pub fn receive_file_batch(line: String) -> Result<Vec<String>, String> {
    let mut np = parse(&line)?;
    let can_add_to_batch = share::receive_file_batch(&mut np);
    let wire = np.serialize_with_id(0).map_err(|e| e.to_string())?;
    Ok(vec![can_add_to_batch.to_string(), wire])
}
