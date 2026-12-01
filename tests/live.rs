//! Against the real services: `cargo test --release --test live -- --ignored --nocapture --test-threads=1`.

use noctorium_engine::newpipe::NewPipe;
use noctorium_engine::{Engine, Options, Provider};
use std::path::PathBuf;
use std::time::Instant;

fn options(extractor: PathBuf) -> Options {
    let own = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Noctorium/cli/bin/yt-dlp.exe")).filter(|p| p.is_file());
    Options { newpipe: NewPipe::process("java".into(), extractor), yt_dlp: Some(own.unwrap_or_else(|| "yt-dlp".into())) }
}

fn real() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("extractor/build/install/noctorium-extractor/lib")
}

#[tokio::test]
#[ignore]
async fn forty_songs_play() {
    let engine = Engine::new(options(real()));
    engine.warm().await;
    let mut tally = std::collections::HashMap::<String, usize>::new();
    let mut times = vec![];
    for query in ["taylor swift", "kendrick lamar", "metallica", "aphex twin", "bad bunny", "bach", "lo-fi", "skrillex"] {
        let found = engine.search(query, &Provider::ALL, |_| {}).await.unwrap();
        for track in found.iter().filter(|t| t.duration_ms.is_some()).take(5) {
            let started = Instant::now();
            let source = match engine.resolve_track(track).await {
                Ok(stream) => stream.source,
                Err(why) => {
                    println!("{} — {} {}: {why}", track.title, track.artist, track.url);
                    "failed".into()
                }
            };
            times.push(started.elapsed().as_millis());
            *tally.entry(source).or_default() += 1;
        }
    }
    times.sort();
    println!("{tally:?}; median {} ms, slowest {} ms", times[times.len() / 2], times.last().unwrap());
    assert!(tally.get("failed").copied().unwrap_or(0) <= 2, "{tally:?}, where a song only subscribers can hear anywhere is one");
}

#[tokio::test]
#[ignore]
async fn yt_dlp_answers_when_newpipe_cannot() {
    let engine = Engine::new(options("no such folder".into()));
    engine.warm().await;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    for url in ["https://music.youtube.com/watch?v=Jb6gcoR266U", "https://soundcloud.com/forss/flickermood"] {
        let started = Instant::now();
        let stream = engine.resolve(url).await;
        println!("{url}: {:?} in {} ms", stream.as_ref().map(|s| s.source.as_str()), started.elapsed().as_millis());
        assert_eq!(stream.unwrap().source, "yt-dlp");
    }
}

#[tokio::test]
#[ignore]
async fn what_newpipe_alone_can_do_is_what_android_has() {
    let engine = Engine::new(Options { newpipe: NewPipe::process("java".into(), real()), yt_dlp: None });
    let mut failed = vec![];
    let mut seen = 0;
    for query in ["taylor swift", "kendrick lamar", "bad bunny", "skrillex", "lofi radio"] {
        for track in engine.search(query, &[Provider::YoutubeMusic, Provider::Youtube], |_| {}).await.unwrap().iter().take(12) {
            seen += 1;
            if let Err(why) = engine.resolve_track(track).await {
                failed.push(format!("{} {why}", track.url));
            }
        }
    }
    println!("{} of {seen}: {failed:?}", seen - failed.len());
    assert!(failed.len() <= 1);
}

/// With the headers the engine gives, the whole of a song is there long before it has played.
#[tokio::test]
#[ignore]
async fn a_whole_song_comes_at_once() {
    let engine = Engine::new(options(real()));
    let http = reqwest::Client::new();
    for id in ["RgKAFK5djSk", "hT_nvWreIhg", "OPf0YbXqDm0", "fJ9rUzIMcZQ"] {
        let stream = engine.resolve(&format!("https://music.youtube.com/watch?v={id}")).await.unwrap();
        let mut sizes = vec![];
        for asked_whole in [true, false] {
            let mut ask = http.get(&stream.url).timeout(std::time::Duration::from_secs(10));
            for (name, value) in stream.headers.iter().filter(|(name, _)| asked_whole || name.as_str() != "Range") {
                ask = ask.header(name, value);
            }
            let mut reply = ask.send().await.unwrap();
            assert!(reply.status().is_success(), "{}", reply.status());
            let (started, mut got) = (Instant::now(), 0);
            while let Ok(Some(some)) = reply.chunk().await {
                got += some.len();
            }
            sizes.push((got, started.elapsed().as_millis()));
        }
        println!("{id} by {}: with a range {} bytes in {} ms, without {} in {} ms", stream.source, sizes[0].0, sizes[0].1, sizes[1].0, sizes[1].1);
        let length = stream.url.split("clen=").nth(1).and_then(|rest| rest.split('&').next()).unwrap();
        assert_eq!(sizes[0].0.to_string(), length, "the whole of it within ten seconds");
    }
}

#[tokio::test]
#[ignore]
async fn half_a_minute_is_not_the_song() {
    let engine = Engine::new(options(real()));
    let subscribers = "https://soundcloud.com/kendrick-lamar-music/not-like-us";
    assert!(engine.resolve(subscribers).await.unwrap_err().contains("Go+"));
    let elsewhere = engine.resolve_any(subscribers, &["https://music.youtube.com/watch?v=Jb6gcoR266U".into()]).await.unwrap();
    assert!(elsewhere.url.contains("googlevideo"));
    // And through yt-dlp alone, which offers the preview.
    let only_yt_dlp = Engine::new(options("no such folder".into()));
    assert!(only_yt_dlp.resolve(subscribers).await.is_err());
}

#[tokio::test]
#[ignore]
async fn one_song_asked_for_twenty_times_at_once_is_found_once() {
    let engine = Engine::new(options(real()));
    engine.warm().await;
    let mut asked = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let engine = engine.clone();
        asked.spawn(async move { engine.resolve("https://youtu.be/4NRXx6U8ABQ").await.unwrap().url });
    }
    let urls: std::collections::HashSet<String> = asked.join_all().await.into_iter().collect();
    assert_eq!(urls.len(), 1);
    // Failures are not kept: asked again, it is looked for again.
    assert!(engine.resolve("https://youtu.be/AAAAAAAAAAA").await.is_err());
    engine.forget("https://music.youtube.com/watch?v=4NRXx6U8ABQ");
    assert!(engine.resolve("https://youtu.be/4NRXx6U8ABQ").await.is_ok());
}

#[tokio::test]
#[ignore]
async fn the_worker_comes_back() {
    let engine = Engine::new(options(real()));
    assert!(engine.search("queen", &[Provider::YoutubeMusic], |_| {}).await.is_ok());
    engine.stop_newpipe().await;
    assert!(engine.search("abba", &[Provider::YoutubeMusic], |_| {}).await.is_ok());
    let suggestions = engine.suggest("daft pu").await.unwrap();
    assert!(suggestions.iter().any(|s| s.contains("daft punk")), "{suggestions:?}");
}
