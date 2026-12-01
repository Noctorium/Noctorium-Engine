# Noctorium Engine

Finds songs and their audio, as fast as the services allow. Noctorium's desktop, CLI and Android apps have it as a choice
in their settings, off until chosen.

- **`extractor/`** (Kotlin): NewPipe Extractor, kept running as a worker.
- **`android/`** (Kotlin): the same two as an Android library, in the app's own process.
- **`src/`** (Rust): searches every service at once, ranks what they find, checks the audio, remembers it, and has
  yt-dlp ready for what NewPipe cannot play.

## What makes it fast

Measured on one Windows computer, 30 November 2026; `bench` measures yours.

| | yt-dlp, run for each | Engine | Engine, Android 15 emulator |
|---|---|---|---|
| First search results | 3.0 s | 0.15–0.25 s | 0.24–0.36 s |
| All three services' results | | 0.5 s | 0.7 s |
| A song's audio | 3.4 s | 0.25 s | 0.3 s |
| The same song again | 3.4 s | at once | at once |

- NewPipe stays running, so the JVM starting is paid for once. It is asked for the audio alone: the related videos it
  would fetch too were four fifths of the wait.
- yt-dlp waits already started, with its stdin open, so its backup answer takes about 2 s rather than 3.4.
- NewPipe has 0.8 s alone; after that, or as soon as it fails, yt-dlp is asked as well and the first that plays wins.
- The first result's audio is found while the list is being read, so playing it is immediate.
- Every address is checked **at its end**. YouTube serves the start of some and refuses the rest, so one that looked
  fine would stop a minute in. About one in fifty is like that, at random, and asking NewPipe again gets a good one.
- A song comes with the headers to ask for it with. YouTube sends one asked for without a range at about twice the speed
  it plays, and one asked for with a range at once: all of it is there a few seconds in, and plays on when the network goes.
- A song SoundCloud keeps for its subscribers, of which it offers half a minute, is found on YouTube Music instead.

## A better search

YouTube Music, SoundCloud and YouTube together, with each song listed once and its other addresses kept to fall back
on. Forgives slips (`dont stpo me now`), accents and punctuation. Covers, karaoke, sped-up versions and the like go
below the song unless the search names one, and an artist's own song goes above re-uploads of it.

## Trying it

Needs Rust, a JDK 21 and yt-dlp (Noctorium's own is found); `mpv` to hear anything.

    cd extractor && ./gradlew installDist && cd ..
    cargo run --release             # search and play from the keyboard
    cargo run --release -- bench
    cargo test && (cd extractor && ./gradlew test)
    cargo test --release --test live -- --ignored --nocapture --test-threads=1   # the real services

`NOCTORIUM_JAVA`, `NOCTORIUM_EXTRACTOR` (the folder of jars) and `NOCTORIUM_YTDLP_PATH` name other ones.

## On Android

    cd android && ./gradlew assembleRelease           # build/outputs/aar, for 64- and 32-bit ARM and x86-64
    ./gradlew connectedDebugAndroidTest               # on a phone or emulator, the real services

Needs the NDK (28.2) and Rust's Android targets: `rustup target add aarch64-linux-android armv7-linux-androideabi
x86_64-linux-android`, or unpacked by hand in the folder `NOCTORIUM_RUST_STD` names. Android 8 and up.

    val engine = NoctoriumEngine()                    // one for the whole app
    val songs = engine.search("daft punk") { soFar -> … }
    val audio = engine.resolve(songs.first())         // audio.url and audio.headers, for Media3 or anything else

There is no yt-dlp there: Android starts no programs an app brings with it. NewPipe alone, asked twice when need be,
resolved 59 of 60 YouTube songs; the other needs an account of age.

## In an app on a computer

    cd jvm && ./gradlew test jar                      # build/libs/noctorium-engine.jar, with this computer's core

The same `NoctoriumEngine` as on Android, in the app's own process. A tag `v…` releases that jar with the core for Windows,
Linux and both kinds of Mac, and the Android library. Set `noctorium.engine.folder` to where the core may be unpacked.

## For another program

`noctorium-engine serve` reads one JSON request per line and answers each in its own time, by its `id`:

    {"id":1,"op":"search","query":"daft punk"}        -> {"id":1,"partly":[…]} as services answer, then {"id":1,"ok":[…]}
    {"id":2,"op":"suggest","query":"daft pu"}         -> {"id":2,"ok":["daft punk",…]}
    {"id":3,"op":"resolve","track":{…}}               -> {"id":3,"ok":{"url":"…","hls":false,"mime":"audio/webm","headers":{"Range":"bytes=0-"},…}}
    {"id":4,"op":"forget","url":"…"}                  -> the player was refused it; without a url, forgets everything

A song is one that a search gave, or `"url"` alone. A failure is `{"id":…,"error":"why"}`. Ask for a queue's next song early and ignore the answer: it is then ready.
