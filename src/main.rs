use noctorium_engine::newpipe::NewPipe;
use noctorium_engine::serve::{self, ready};
use noctorium_engine::{Engine, Options, Provider, Track};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, BufReader};

const USAGE: &str = "noctorium-engine            search and play from the keyboard, to try it
noctorium-engine bench      time searches and songs
noctorium-engine serve      one JSON request per line in, answers out (see the README)";

#[tokio::main]
async fn main() {
    let engine = Engine::new(options());
    match std::env::args().nth(1).as_deref() {
        None => try_it(engine).await,
        Some("bench") => bench(engine).await,
        Some("serve") => serve(engine).await,
        Some(_) => println!("{USAGE}"),
    }
}

fn options() -> Options {
    let named = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    // Beside the program once packed; in the build folders while it is being made.
    let extractor = named("NOCTORIUM_EXTRACTOR").or_else(|| Some(here.join("extractor")).filter(|p| p.is_dir())).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("extractor/build/install/noctorium-extractor/lib")
    });
    // Noctorium's own yt-dlp before whatever is on PATH, which another program may have left to go stale.
    let program = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let own = named("LOCALAPPDATA").map(|p| p.join("Noctorium/cli/bin").join(program)).filter(|p| p.is_file());
    Options {
        newpipe: NewPipe::process(named("NOCTORIUM_JAVA").unwrap_or_else(|| "java".into()), extractor),
        yt_dlp: Some(named("NOCTORIUM_YTDLP_PATH").or(own).unwrap_or_else(|| program.into())),
    }
}

fn mpv() -> PathBuf {
    let own = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Noctorium/cli/bin/mpv.exe")).filter(|p| p.is_file());
    own.unwrap_or_else(|| "mpv".into())
}

async fn try_it(engine: Arc<Engine>) {
    let warm = engine.clone();
    tokio::spawn(async move { warm.warm().await });
    println!("Type a search. Then a number to play it, or ? and the start of a search for suggestions. Ctrl+C leaves.");
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut list: Vec<Track> = vec![];
    let mut playing: Option<tokio::process::Child> = None;
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let Ok(Some(line)) = lines.next_line().await else { return };
        let line = line.trim();
        let started = Instant::now();
        if let Some(start) = line.strip_prefix('?') {
            match engine.suggest(start).await {
                Ok(found) => println!("{}\n[{} ms]", found.join("\n"), started.elapsed().as_millis()),
                Err(why) => println!("{why}"),
            }
        } else if let Some(track) = line.parse::<usize>().ok().and_then(|n| list.get(n.wrapping_sub(1))) {
            match engine.resolve_track(track).await {
                Ok(stream) => {
                    println!("{} — {}, found by {} in {} ms", track.title, track.artist, stream.source, started.elapsed().as_millis());
                    if let Some(mut old) = playing.take() {
                        let _ = old.kill().await;
                    }
                    let mut command = tokio::process::Command::new(mpv());
                    command.args(["--no-video", "--really-quiet", "--no-terminal"]).kill_on_drop(true);
                    // mpv asks with a range of its own.
                    if let Some(agent) = stream.headers.get("User-Agent") {
                        command.arg(format!("--user-agent={agent}"));
                    }
                    match command.arg("--").arg(&stream.url).spawn() {
                        Ok(child) => playing = Some(child),
                        Err(e) => println!("mpv could not start: {e}"),
                    }
                }
                Err(why) => println!("{why}"),
            }
        } else if !line.is_empty() {
            let found = engine.search(line, &Provider::ALL, |so_far| println!("[{} ms: {} so far]", started.elapsed().as_millis(), so_far.len()));
            match found.await {
                Ok(found) => {
                    println!("[{} ms: {}]", started.elapsed().as_millis(), found.len());
                    if let Some(first) = found.first() {
                        ready(&engine, first);
                    }
                    for (at, t) in found.iter().take(12).enumerate() {
                        let time = t.duration_ms.map_or(String::new(), |ms| format!("{}:{:02}", ms / 60_000, ms / 1000 % 60));
                        println!("{:>2}  {} — {}  {time}  {}{}", at + 1, t.title, t.artist, t.provider.name(), if t.also.is_empty() { "" } else { " +" });
                    }
                    list = found;
                }
                Err(why) => println!("{why}"),
            }
        }
    }
}

async fn serve(engine: Arc<Engine>) {
    let warm = engine.clone();
    tokio::spawn(async move { warm.warm().await });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(text)) = lines.next_line().await {
        let engine = engine.clone();
        tokio::spawn(async move {
            serve::request(&engine, &text, &|answer| {
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "{answer}");
                let _ = out.flush();
            })
            .await
        });
    }
}

async fn bench(engine: Arc<Engine>) {
    let started = Instant::now();
    engine.warm().await;
    println!("warm-up                    {:>5} ms, once, before anyone is waiting\n", started.elapsed().as_millis());
    let queries = ["daft punk around the world", "bohemian rhapsody", "blinding lights weeknd", "radiohead creep", "billie eilish birds of a feather", "nujabes feather", "dont stpo me now", "lofi hip hop"];
    let (mut firsts, mut wholes, mut finds, mut agains) = (vec![], vec![], vec![], vec![]);
    for query in queries {
        let started = Instant::now();
        let mut first = None;
        let found = engine.search(query, &Provider::ALL, |_| first = first.or(Some(started.elapsed().as_millis()))).await;
        let whole = started.elapsed().as_millis();
        let Some(track) = found.as_ref().ok().and_then(|f| f.first()) else {
            println!("{query}: {found:?}");
            continue;
        };
        firsts.push(first.unwrap_or(whole));
        wholes.push(whole);
        let started = Instant::now();
        let stream = engine.resolve_track(track).await;
        let find = started.elapsed().as_millis();
        let started = Instant::now();
        let _ = engine.resolve(&track.url).await;
        agains.push(started.elapsed().as_micros());
        let by = match &stream {
            Ok(s) => {
                finds.push(find);
                s.source.clone()
            }
            Err(why) => why.clone(),
        };
        println!("{query:<34} first {:>4}  all {whole:>4}  audio {find:>5} ms by {by}  -> {} — {}", first.unwrap_or(whole), track.title, track.artist);
    }
    let middle = |mut times: Vec<u128>| {
        times.sort();
        times.get(times.len() / 2).copied().unwrap_or(0)
    };
    println!("\nmedian: first results {} ms, all results {} ms, audio {} ms, audio again {} µs", middle(firsts), middle(wholes), middle(finds), middle(agains));
}
