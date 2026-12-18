//! `helpers/VideoUrlsHelper.kt`, ported by reading: the "continue watching" link of a video
//! that stopped playing on the other device, with the position it stopped at.

use std::sync::LazyLock;

use regex::Regex;

const SECONDS_IN_MINUTE: i64 = 60;
const MINUTES_IN_HOUR: i64 = 60;
const SECONDS_IN_HOUR: i64 = SECONDS_IN_MINUTE * MINUTES_IN_HOUR;

/// PeerTube uses a Flickr Base58 short UUID (alphanumeric without 0, O, I and l), 22 characters.
static PEERTUBE_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/w/[1-9a-km-zA-HJ-NP-Z]{22}(\?.+)?$").expect("regex"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+$").expect("regex"));
static DIGITS_S: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+s$").expect("regex"));
static HMS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+[hH])?(\d+[mM])?\d+[sS]$").expect("regex"));
static YOUTUBE_TV: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"youtube\.com/tv.*#/watch").expect("regex"));

/// The host (lower-cased) and path of an absolute URL, as `java.net.URL` splits it; `None`
/// where `URL` would throw `MalformedURLException`.
fn host_and_path(address: &str) -> Option<(String, String)> {
    let (scheme, rest) = address.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "ftp" | "file" | "jar") {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host_port.starts_with('[') {
        host_port.split_inclusive(']').next().unwrap_or(host_port)
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    };
    let after = &rest[end..];
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    Some((host.to_lowercase(), after[..path_end].to_string()))
}

/// `formatUriWithSeek`; `None` where the original throws `MalformedURLException`.
pub fn format_uri_with_seek(address: &str, position_millis: i64) -> Option<String> {
    let position_seconds = position_millis / 1000;
    if position_seconds <= 0 {
        return Some(address.to_string());
    }
    let (host, path) = host_and_path(address)?;
    Some(if ["youtube.com", "youtu.be", "pornhub.com"].iter().any(|site| host.contains(site)) {
        edit_or_add_parameter(address, "t", &DIGITS, &position_seconds.to_string())
    } else if host.contains("vimeo.com") {
        edit_or_add_parameter(address, "t", &DIGITS_S, &format!("{position_seconds}s"))
    } else if host.contains("dailymotion.com") {
        edit_or_add_parameter(address, "start", &DIGITS, &position_seconds.to_string())
    } else if host.contains("twitch.tv") {
        edit_or_add_parameter(address, "t", &HMS, &format_timestamp_hms(position_seconds))
    } else if PEERTUBE_PATH.is_match(&path) {
        edit_or_add_parameter(address, "start", &HMS, &format_timestamp_hms(position_seconds))
    } else {
        address.to_string()
    })
}

/// `editOrAddParameter`. `value_pattern` must be anchored (`matches` in the original).
pub fn edit_or_add_parameter(url: &str, parameter: &str, value_pattern: &Regex, new_value: &str) -> String {
    let (without_fragment, fragment) = match url.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let (base_url, query) = without_fragment.split_once('?').unwrap_or((without_fragment, ""));
    // `associate` into a LinkedHashMap: first position, last value.
    let mut params: Vec<(String, String)> = Vec::new();
    for part in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        match params.iter_mut().find(|(key, _)| key == k) {
            Some(entry) => entry.1 = v.to_string(),
            None => params.push((k.to_string(), v.to_string())),
        }
    }
    match params.iter_mut().find(|(key, _)| key == parameter) {
        Some(entry) => {
            if !value_pattern.is_match(&entry.1) {
                return url.to_string();
            }
            entry.1 = new_value.to_string();
        }
        None => params.push((parameter.to_string(), new_value.to_string())),
    }
    let new_query = params.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
    let new_url = if new_query.is_empty() { base_url.to_string() } else { format!("{base_url}?{new_query}") };
    match fragment {
        Some(f) => format!("{new_url}#{f}"),
        None => new_url,
    }
}

/// `convertToAndFromYoutubeTvLinks`; a computer is never a TV.
pub fn convert_to_and_from_youtube_tv_links(url: &str, want_tv_links: bool) -> String {
    if url.contains("youtube.com/watch") || url.contains("youtube.com/tv") {
        let is_tv_link = YOUTUBE_TV.is_match(url);
        if want_tv_links && !is_tv_link {
            return url.replace("youtube.com/watch", "youtube.com/tv#/watch");
        } else if !want_tv_links && is_tv_link {
            return YOUTUBE_TV.replace_all(url, "youtube.com/watch").into_owned();
        }
    }
    url.to_string()
}

/// `formatTimestampHMS`: seconds as e.g. "01h02m34s".
fn format_timestamp_hms(timestamp: i64) -> String {
    if timestamp == 0 {
        return "0s".into();
    }
    let seconds = timestamp % SECONDS_IN_MINUTE;
    let minutes = (timestamp / SECONDS_IN_MINUTE) % MINUTES_IN_HOUR;
    let hours = timestamp / SECONDS_IN_HOUR;
    let pad = |s: String| format!("{s:0>3}");
    let hours_text = if hours > 0 { pad(format!("{hours}h")) } else { String::new() };
    let minutes_text = if minutes > 0 || hours > 0 { pad(format!("{minutes}m")) } else { String::new() };
    format!("{hours_text}{minutes_text}{}", pad(format!("{seconds}s")))
}

#[cfg(test)]
mod tests {
    //! `VideoUrlsHelperTest.kt`, case for case.
    use super::*;

    fn seek(url: &str, ms: i64) -> String {
        format_uri_with_seek(url, ms).unwrap()
    }

    #[test]
    fn youtube_tv_links_conversion() {
        let complex =
            "https://www.youtube.com/tv?is_account_switch=1&hrld=2&fltor=1#/watch?v=ZN471HiQD3o&t=13";
        let tv = "https://www.youtube.com/tv#/watch?v=ZN471HiQD3o&t=13";
        let pc = "https://www.youtube.com/watch?v=ZN471HiQD3o&t=13";
        let unrelated = "https://www.youtube.com/healthz";
        let check = |is_tv, input: &str, expected: &str| {
            assert_eq!(convert_to_and_from_youtube_tv_links(input, is_tv), expected, "{is_tv} {input}");
        };
        check(true, pc, tv);
        check(true, tv, tv);
        check(true, complex, complex);
        check(true, unrelated, unrelated);
        check(false, pc, pc);
        check(false, tv, pc);
        check(false, complex, pc);
        check(false, unrelated, unrelated);
    }

    #[test]
    fn sites() {
        let yt = "https://www.youtube.com/watch?v=ovX5G0O5ZvA";
        assert_eq!(seek(yt, 51_000), "https://www.youtube.com/watch?v=ovX5G0O5ZvA&t=51");
        assert_eq!(seek(&format!("{yt}&t=13"), 51_000), "https://www.youtube.com/watch?v=ovX5G0O5ZvA&t=51");
        assert_eq!(
            seek("https://vimeo.com/347119375?foo=bar", 51_000),
            "https://vimeo.com/347119375?foo=bar&t=51s"
        );
        assert_eq!(
            seek("https://vimeo.com/347119375?foo=bar&t=13s", 51_000),
            "https://vimeo.com/347119375?foo=bar&t=51s"
        );
        assert_eq!(seek("https://vimeo.com/347119375", 51_000), "https://vimeo.com/347119375?t=51s");
        assert_eq!(seek("https://vimeo.com/347119375?t=13s", 51_000), "https://vimeo.com/347119375?t=51s");
        assert_eq!(
            seek("https://www.dailymotion.com/video/xnopyt?foo=bar&start=13", 51_000),
            "https://www.dailymotion.com/video/xnopyt?foo=bar&start=51"
        );
        assert_eq!(
            seek("https://www.twitch.tv/videos/123?foo=bar&t=1h2m3s", 10_000_000),
            "https://www.twitch.tv/videos/123?foo=bar&t=02h46m40s"
        );
        assert_eq!(seek("https://example.org/cool_video.mp4", 51_000), "https://example.org/cool_video.mp4");
        assert_eq!(seek(yt, 999), yt);
        assert_eq!(format_uri_with_seek("notaurl", 51_000), None);
        // A value that is not in the expected format leaves the URL alone.
        assert_eq!(seek(&format!("{yt}&t=1m"), 51_000), format!("{yt}&t=1m"));
    }

    #[test]
    fn peertube() {
        let valid = [
            (
                "https://video.blender.org/w/472h2s5srBFmAThiZVw96R",
                "https://video.blender.org/w/472h2s5srBFmAThiZVw96R?start=01m30s",
            ),
            (
                "https://video.blender.org/w/mDyZP2TrdjjjNRMoVUgPM2?start=01m27s",
                "https://video.blender.org/w/mDyZP2TrdjjjNRMoVUgPM2?start=01m30s",
            ),
            (
                "https://video.blender.org/w/evhMcVhvK6VeAKJwCSuHSe#potato",
                "https://video.blender.org/w/evhMcVhvK6VeAKJwCSuHSe?start=01m30s#potato",
            ),
            (
                "https://video.blender.org/w/54tzKpEguEEu26Hi8Lcpna?start=01m27s#potato",
                "https://video.blender.org/w/54tzKpEguEEu26Hi8Lcpna?start=01m30s#potato",
            ),
            (
                "https://video.blender.org/w/o5VtGNQaNpFNNHiJbLy4eM?start=01m27s",
                "https://video.blender.org/w/o5VtGNQaNpFNNHiJbLy4eM?start=01m30s",
            ),
        ];
        for (from, to) in valid {
            assert_eq!(seek(from, 90_000), to);
        }
        for url in [
            "https://video.blender.org/w/472h2s5srBFmAOhiZVw96R?start=01m27s",
            "https://video.blender.org/w/mDyZP2TrdjjjNIMoVUgPM2?start=01m27s",
            "https://video.blender.org/w/evhMcVhvK6VeAlJwCSuHSe?start=01m27s",
            "https://video.blender.org/w/54tzKpEguEEu20Hi8Lcpna?start=01m27s",
            "https://video.blender.org/w/o5VtGNQaNpFNHiJbLy4eM?start=01m27s",
            "https://video.blender.org/w/hb43bRmBzNpHd4sW74Y4cyAB?start=01m27s",
        ] {
            assert_eq!(seek(url, 90_000), url);
        }
    }

    #[test]
    fn hms() {
        assert_eq!(format_timestamp_hms(0), "0s");
        assert_eq!(format_timestamp_hms(5), "05s");
        assert_eq!(format_timestamp_hms(3600), "01h00m00s");
        assert_eq!(format_timestamp_hms(36_000 * 10), "100h00m00s");
    }
}
