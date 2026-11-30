use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    YoutubeMusic,
    Youtube,
    Soundcloud,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::YoutubeMusic, Provider::Soundcloud, Provider::Youtube];

    pub fn name(self) -> &'static str {
        match self {
            Provider::YoutubeMusic => "youtube_music",
            Provider::Youtube => "youtube",
            Provider::Soundcloud => "soundcloud",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub provider: Provider,
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub artwork: Option<String>,
    #[serde(default)]
    pub plays: Option<u64>,
    /// The same song elsewhere, best first: what to play if `url` will not.
    #[serde(default)]
    pub also: Vec<String>,
}

/// What a song's address stands for, so one video asked for three ways is found once; `None` for anything that is
/// not a YouTube or SoundCloud address. Nothing else may reach the extractors, which would fetch whatever they are given.
pub fn key_of(url: &str) -> Option<String> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") || !parsed.username().is_empty() || parsed.port().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(host);
    let video = match host {
        "youtube.com" | "music.youtube.com" => match parsed.query_pairs().find(|(name, _)| name == "v") {
            Some((_, id)) => id.into_owned(),
            None => parsed.path().strip_prefix("/shorts/")?.to_owned(),
        },
        "youtu.be" => parsed.path().trim_matches('/').to_owned(),
        "soundcloud.com" => {
            let path = parsed.path().trim_matches('/');
            return path.contains('/').then(|| format!("sc:{path}"));
        }
        _ => return None,
    };
    let valid = video.len() == 11 && video.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then(|| format!("yt:{video}"))
}

#[cfg(test)]
mod tests {
    use super::key_of;

    #[test]
    fn one_video_has_one_key() {
        for url in [
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?t=3",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
        ] {
            assert_eq!(key_of(url).as_deref(), Some("yt:dQw4w9WgXcQ"), "{url}");
        }
        assert_eq!(key_of("https://soundcloud.com/a/b?si=1").as_deref(), Some("sc:a/b"));
    }

    #[test]
    fn nothing_else_reaches_an_extractor() {
        for url in [
            "http://127.0.0.1/watch?v=dQw4w9WgXcQ",
            "file:///etc/passwd",
            "https://youtube.com.evil.test/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ\nhttps://evil.test",
            "https://soundcloud.com/a",
            "https://youtube.com/watch?v=short",
            "--exec=calc",
        ] {
            assert_eq!(key_of(url), None, "{url}");
        }
    }
}
