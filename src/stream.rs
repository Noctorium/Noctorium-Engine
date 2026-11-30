use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where a song's audio is, until `expires` (seconds since 1970).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    pub url: String,
    #[serde(default)]
    pub hls: bool,
    #[serde(default)]
    pub mime: Option<String>,
    /// The browser the address was issued to, when it matters.
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub expires: u64,
    /// "newpipe" or "yt-dlp".
    #[serde(default)]
    pub source: String,
}

/// YouTube's addresses say when they end; nobody else's do, and they last a while longer than this.
const UNSAID: u64 = 10 * 60;
/// Dropped this long before the end, so a song started on the last of it still plays through.
const MARGIN: u64 = 15 * 60;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn parameter(url: &str, name: &str) -> Option<u64> {
    reqwest::Url::parse(url).ok()?.query_pairs().find(|(n, _)| n == name)?.1.parse().ok()
}

pub fn expiry(url: &str, now: u64) -> u64 {
    parameter(url, "expire").map_or(now + UNSAID, |at| at.saturating_sub(MARGIN))
}

/// The bytes that tell whether all of an address plays. YouTube serves the start of some it then refuses the rest
/// of, so it is the last byte that is asked for, not the first.
fn probe(url: &str) -> String {
    let last = parameter(url, "clen").map_or(0, |length| length.saturating_sub(1));
    format!("bytes={last}-{last}")
}

/// Whether the service serves the whole of `stream`.
pub async fn plays(http: &reqwest::Client, stream: &Stream) -> Result<(), String> {
    let mut ask = http.get(&stream.url).timeout(Duration::from_secs(6));
    if !stream.hls {
        ask = ask.header("Range", probe(&stream.url));
    }
    if let Some(agent) = &stream.user_agent {
        ask = ask.header("User-Agent", agent);
    }
    let reply = ask.send().await.map_err(|e| format!("its audio could not be reached: {}", e.without_url()))?;
    if reply.status().is_success() { Ok(()) } else { Err(format!("its audio was refused ({})", reply.status().as_u16())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_dropped_before_it_ends() {
        assert_eq!(expiry("https://a.googlevideo.com/videoplayback?expire=10000", 0), 10_000 - MARGIN);
        assert_eq!(expiry("https://cf-media.sndcdn.com/x.mp3", 100), 100 + UNSAID);
    }

    #[test]
    fn the_end_is_what_is_probed() {
        assert_eq!(probe("https://a.googlevideo.com/videoplayback?clen=5000"), "bytes=4999-4999");
        assert_eq!(probe("https://cf-media.sndcdn.com/x.mp3"), "bytes=0-0");
    }
}
