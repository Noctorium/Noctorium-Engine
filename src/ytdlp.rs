use crate::newpipe::quiet;
use crate::stream::Stream;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Child;
use tokio::sync::Mutex;

/// Never the half minute SoundCloud gives of a subscriber's song: a preview is not the song.
const FORMAT: &str = "bestaudio[format_id!*=preview]/best[format_id!*=preview]";
const PATIENCE: Duration = Duration::from_secs(30);

/// yt-dlp, with one always started and waiting on its stdin for an address: the second and a half it takes to
/// start is spent before anybody is waiting. Each answers once and the next is started in its place.
pub struct YtDlp {
    program: PathBuf,
    spare: Mutex<Option<Child>>,
}

impl YtDlp {
    pub fn new(program: PathBuf) -> Self {
        Self { program, spare: Mutex::new(None) }
    }

    fn start(&self) -> Result<Child, String> {
        quiet(&self.program)
            .args(["--ignore-config", "--no-playlist", "--no-warnings", "--format", FORMAT])
            .args(["--print", "%(.{url,protocol,ext,http_headers})j", "--batch-file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("yt-dlp could not start: {e}"))
    }

    /// Has one waiting.
    pub async fn warm(&self) {
        let mut spare = self.spare.lock().await;
        if spare.is_none() {
            *spare = self.start().ok();
        }
    }

    /// `url` has been through [crate::track::key_of], so it is one address on one line.
    pub async fn resolve(&self, url: &str) -> Result<Stream, String> {
        let mut spare = self.spare.lock().await.take();
        let alive = spare.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        let mut child = match spare.filter(|_| alive) {
            Some(waiting) => waiting,
            None => self.start()?,
        };
        self.warm().await;
        let mut stdin = child.stdin.take().expect("piped");
        stdin.write_all(format!("{url}\n").as_bytes()).await.map_err(|e| format!("yt-dlp stopped: {e}"))?;
        // Closing its stdin is what tells it the list is complete.
        drop(stdin);
        let done = tokio::time::timeout(PATIENCE, child.wait_with_output())
            .await
            .map_err(|_| "yt-dlp took too long".to_owned())?
            .map_err(|e| format!("yt-dlp stopped: {e}"))?;
        parse(&String::from_utf8_lossy(&done.stdout)).ok_or_else(|| {
            let said = String::from_utf8_lossy(&done.stderr);
            said.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp found no audio").to_owned()
        })
    }
}

fn parse(output: &str) -> Option<Stream> {
    let found: Value = output.lines().find_map(|line| serde_json::from_str(line.trim()).ok())?;
    Some(Stream {
        url: found["url"].as_str().filter(|u| u.starts_with("http"))?.to_owned(),
        hls: found["protocol"].as_str().is_some_and(|p| p.starts_with("m3u8")),
        mime: found["ext"].as_str().map(|ext| format!("audio/{ext}")),
        headers: found["http_headers"]["User-Agent"].as_str().map(|agent| ("User-Agent".to_owned(), agent.to_owned())).into_iter().collect(),
        expires: 0,
        source: "yt-dlp".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn reads_what_yt_dlp_prints() {
        let said = "noise\n{\"url\": \"https://a/b\", \"protocol\": \"m3u8_native\", \"ext\": \"mp3\", \"http_headers\": {\"User-Agent\": \"UA\"}}\n";
        let stream = parse(said).unwrap();
        assert_eq!((stream.url.as_str(), stream.hls, stream.headers["User-Agent"].as_str()), ("https://a/b", true, "UA"));
        assert!(parse("ERROR: gone").is_none());
    }
}
