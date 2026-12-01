use crate::newpipe::NewPipe;
use crate::rank::{plain, rank, same};
use crate::stream::{self, Stream, now};
use crate::track::{Provider, Track, key_of};
use crate::ytdlp::YtDlp;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;
use tokio::task::JoinSet;

/// How long NewPipe is given alone before yt-dlp is asked as well. It answers in about a third of a second; well past
/// that, it is more likely to be failing, and yt-dlp needs nearly two.
const HEAD_START: Duration = Duration::from_millis(800);
const SEARCH_KEPT: Duration = Duration::from_secs(10 * 60);
const MOST_KEPT: usize = 500;
/// Any ordinary video: asked for at the start only so YouTube's player code has been fetched by the first real one.
const WARM_UP: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

pub struct Options {
    pub newpipe: NewPipe,
    /// None where no program can be started, as on Android.
    pub yt_dlp: Option<PathBuf>,
}

struct Found {
    at: Instant,
    tracks: Vec<Track>,
}

pub struct Engine {
    newpipe: NewPipe,
    yt_dlp: Option<YtDlp>,
    http: reqwest::Client,
    /// Each song's audio, found once however many ask at the same time.
    streams: Mutex<HashMap<String, Arc<OnceCell<Stream>>>>,
    searches: Mutex<HashMap<String, Found>>,
}

impl Engine {
    pub fn new(options: Options) -> Arc<Self> {
        Arc::new(Self {
            newpipe: options.newpipe,
            yt_dlp: options.yt_dlp.map(YtDlp::new),
            http: reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build().expect("a TLS client"),
            streams: Mutex::default(),
            searches: Mutex::default(),
        })
    }

    /// Everything slow about the first song, done before there is one.
    pub async fn warm(&self) {
        let yt_dlp = async {
            if let Some(yt_dlp) = &self.yt_dlp {
                yt_dlp.warm().await;
            }
        };
        let _ = tokio::join!(self.newpipe.resolve(WARM_UP), yt_dlp);
    }

    /// Every service at once. `partly` is given the list so far each time one answers, so there is something to
    /// show as soon as the quickest has; what is returned is the whole. Fails only when every service did.
    pub async fn search(
        self: &Arc<Self>,
        query: &str,
        providers: &[Provider],
        mut partly: impl FnMut(&[Track]),
    ) -> Result<Vec<Track>, String> {
        let words = plain(query);
        if words.is_empty() {
            return Ok(vec![]);
        }
        let key = format!("{providers:?} {words}");
        if let Some(kept) = self.searches.lock().unwrap().get(&key).filter(|f| f.at.elapsed() < SEARCH_KEPT) {
            return Ok(kept.tracks.clone());
        }
        let mut asked = JoinSet::new();
        for (at, provider) in providers.iter().copied().enumerate() {
            let (engine, query) = (self.clone(), query.to_owned());
            asked.spawn(async move {
                let answer = engine.newpipe.search(provider.name(), &query).await;
                (at, answer.and_then(|v| serde_json::from_value::<Vec<Track>>(v).map_err(|e| e.to_string())))
            });
        }
        let mut lists = vec![Vec::new(); providers.len()];
        let mut failure = None;
        let mut answered = 0;
        while let Some(done) = asked.join_next().await {
            match done {
                Ok((at, Ok(list))) => {
                    lists[at] = list;
                    answered += 1;
                    if !asked.is_empty() {
                        partly(&rank(query, &lists));
                    }
                }
                Ok((_, Err(why))) => failure = Some(why),
                Err(e) => failure = Some(e.to_string()),
            }
        }
        if answered == 0 {
            return Err(failure.unwrap_or_else(|| "No service was asked".into()));
        }
        let tracks = rank(query, &lists);
        // Only a whole answer is kept: a service that was down for a moment should not be missing for ten minutes.
        if failure.is_none() {
            let mut kept = self.searches.lock().unwrap();
            if kept.len() >= MOST_KEPT {
                kept.clear();
            }
            kept.insert(key, Found { at: Instant::now(), tracks: tracks.clone() });
        }
        Ok(tracks)
    }

    pub async fn suggest(&self, query: &str) -> Result<Vec<String>, String> {
        if plain(query).is_empty() {
            return Ok(vec![]);
        }
        serde_json::from_value(self.newpipe.suggest(query).await?).map_err(|e| e.to_string())
    }

    /// Where `url`'s audio is. From memory if it is known, and once only if it is already being found.
    pub async fn resolve(&self, url: &str) -> Result<Stream, String> {
        let key = key_of(url).ok_or("Only YouTube and SoundCloud songs can be played")?;
        let cell = {
            let mut streams = self.streams.lock().unwrap();
            if streams.get(&key).and_then(|c| c.get()).is_some_and(|s| s.expires <= now()) {
                streams.remove(&key);
            }
            if streams.len() >= MOST_KEPT {
                // Those still being found have someone waiting; everything found can be found again.
                streams.retain(|_, c| c.get().is_none());
            }
            streams.entry(key).or_default().clone()
        };
        cell.get_or_try_init(|| self.find(url)).await.cloned()
    }

    /// The first of `url` and the same song's other addresses that plays.
    pub async fn resolve_any(&self, url: &str, also: &[String]) -> Result<Stream, String> {
        let first = self.resolve(url).await;
        if first.is_ok() {
            return first;
        }
        for other in also {
            if let Ok(stream) = self.resolve(other).await {
                return Ok(stream);
            }
        }
        first
    }

    /// A song's audio: where it was found, where else it was found, and failing all of those the same song on YouTube
    /// Music, which has what SoundCloud keeps for its subscribers.
    pub async fn resolve_track(self: &Arc<Self>, track: &Track) -> Result<Stream, String> {
        let found = self.resolve_any(&track.url, &track.also).await;
        if found.is_ok() || track.provider == Provider::YoutubeMusic {
            return found;
        }
        let query = format!("{} {}", track.artist, track.title);
        let songs = self.search(&query, &[Provider::YoutubeMusic], |_| {}).await.unwrap_or_default();
        match songs.iter().find(|song| same(song, track)) {
            Some(song) => self.resolve(&song.url).await.or(found),
            None => found,
        }
    }

    /// Drops what is known of `url`: a player was refused it, most often because the network changed.
    pub fn forget(&self, url: &str) {
        if let Some(key) = key_of(url) {
            self.streams.lock().unwrap().remove(&key);
        }
    }

    pub fn forget_all(&self) {
        self.streams.lock().unwrap().clear();
    }

    /// Lets the worker go, for a player that has been idle a while; the next question starts it again.
    pub async fn stop_newpipe(&self) {
        self.newpipe.stop().await;
    }

    /// Where NewPipe is in the same program: its answer to a line it was asked.
    pub fn newpipe_answered(&self, line: &str) {
        self.newpipe.answered(line);
    }

    /// NewPipe first; yt-dlp too as soon as NewPipe fails or is slow; whichever plays first wins.
    async fn find(&self, url: &str) -> Result<Stream, String> {
        let newpipe = self.by_newpipe(url);
        tokio::pin!(newpipe);
        let early = tokio::time::timeout(HEAD_START, &mut newpipe).await;
        match early {
            Ok(Ok(stream)) => Ok(stream),
            // A subscriber's song is one for nobody here: straight on to the same song elsewhere.
            Ok(Err(why)) if why.contains("SoundCloud Go+") => Err(why),
            Ok(Err(why)) => self.by_yt_dlp(url).await.map_err(|other| both(&why, &other)),
            Err(_) => {
                let yt_dlp = self.by_yt_dlp(url);
                tokio::pin!(yt_dlp);
                tokio::select! {
                    first = &mut newpipe => match first {
                        Ok(stream) => Ok(stream),
                        Err(why) => yt_dlp.await.map_err(|other| both(&why, &other)),
                    },
                    first = &mut yt_dlp => match first {
                        Ok(stream) => Ok(stream),
                        Err(other) => newpipe.await.map_err(|why| both(&why, &other)),
                    },
                }
            }
        }
    }

    /// Asked twice if need be: now and then YouTube hands out an address it then refuses, and the next is good.
    async fn by_newpipe(&self, url: &str) -> Result<Stream, String> {
        match self.checked(self.ask_newpipe(url).await?).await {
            Ok(stream) => Ok(stream),
            Err(_) => self.checked(self.ask_newpipe(url).await?).await,
        }
    }

    async fn ask_newpipe(&self, url: &str) -> Result<Stream, String> {
        let mut stream: Stream = serde_json::from_value(self.newpipe.resolve(url).await?).map_err(|e| e.to_string())?;
        stream.source = "newpipe".into();
        Ok(stream)
    }

    async fn by_yt_dlp(&self, url: &str) -> Result<Stream, String> {
        let yt_dlp = self.yt_dlp.as_ref().ok_or("yt-dlp is not here")?;
        self.checked(yt_dlp.resolve(url).await?).await
    }

    async fn checked(&self, mut stream: Stream) -> Result<Stream, String> {
        stream::plays(&self.http, &stream).await?;
        stream.expires = stream::expiry(&stream.url, now());
        if let Some(range) = stream::whole(&stream.url, stream.hls) {
            stream.headers.insert("Range".into(), range.into());
        }
        Ok(stream)
    }
}

fn both(newpipe: &str, yt_dlp: &str) -> String {
    format!("NewPipe: {newpipe}; yt-dlp: {yt_dlp}")
}
