//! Receiving shared files, text and links: what a share packet is, file batches, and safe,
//! unused file names.

use crate::NetworkPacket;

pub const PACKET_TYPE_SHARE_REQUEST: &str = "kdeconnect.share.request";
pub const PACKET_TYPE_SHARE_REQUEST_UPDATE: &str = "kdeconnect.share.request.update";
pub const KEY_NUMBER_OF_FILES: &str = "numberOfFiles";
pub const KEY_TOTAL_PAYLOAD_SIZE: &str = "totalPayloadSize";
/// ext4's limit, in UTF-8 bytes.
const MAX_FILE_NAME_BYTES: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// New totals for the running batch.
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

/// Whether this file joins the running batch: only when the packet counts its batch and is not
/// to be opened. A packet without totals becomes a batch of one, its own size.
pub fn receive_file_batch(np: &mut NetworkPacket) -> bool {
    if !np.has(KEY_NUMBER_OF_FILES) {
        np.set_int(KEY_NUMBER_OF_FILES, 1);
        np.set_long(KEY_TOTAL_PAYLOAD_SIZE, np.payload_size());
        return false;
    }
    !np.get_boolean("open", false)
}

/// Characters FAT can't hold become `_`; a name over 255 bytes loses its middle to `...`.
fn safe_file_name(name: &str) -> String {
    let mut chars: Vec<char> = name
        .chars()
        .map(|c| if c.is_control() && c <= '\u{7f}' || "\"*/:<>?\\|".contains(c) { '_' } else { c })
        .collect();
    let bytes = |c: &[char]| c.iter().map(|c| c.len_utf8()).sum::<usize>();
    if bytes(&chars) > MAX_FILE_NAME_BYTES {
        while bytes(&chars) > MAX_FILE_NAME_BYTES - 3 {
            chars.remove(chars.len() / 2);
        }
        let at = chars.len() / 2;
        chars.splice(at..at, ['.'; 3]);
    }
    chars.into_iter().collect()
}

/// A safe name for `filename` that no file in `existing_names` has: the last path component,
/// without trailing dots, then `name (1).ext`, `name (2).ext` and on until one is free.
pub fn find_valid_non_existing_file_name(existing_names: &[String], filename: &str) -> String {
    let trimmed = filename.trim_end_matches('.');
    let path = if trimmed.is_empty() { "bad_name_file" } else { trimmed };
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let (base, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (0u64..)
        .map(|n| {
            let numbered = if n == 0 { base.to_string() } else { format!("{base} ({n})") };
            safe_file_name(&if ext.is_empty() { numbered } else { format!("{numbered}.{ext}") })
        })
        .find(|candidate| !existing_names.contains(candidate))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        let taken = ["a.txt".to_string(), "a (1).txt".to_string()];
        assert_eq!(find_valid_non_existing_file_name(&taken, "dir/a.txt"), "a (2).txt");
        assert_eq!(find_valid_non_existing_file_name(&[], "..."), "bad_name_file");
        assert_eq!(find_valid_non_existing_file_name(&[], "a:b?.txt"), "a_b_.txt");
        let long = find_valid_non_existing_file_name(&[], &"é".repeat(200));
        assert!(long.len() <= 255 && long.contains("..."));
    }
}
