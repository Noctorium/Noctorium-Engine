//! Puts what several services found into one list, the song that was meant first and each song once.

use crate::track::{Provider, Track};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Lower case, no accents, punctuation as spaces: how both sides of every comparison are written.
pub fn plain(text: &str) -> String {
    let folded: String = text
        .nfkd()
        .filter(|c| !is_combining_mark(*c) && *c != '\'' && *c != '’')
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Other versions of a song. Wanted when the search names one, and in the way when it does not.
const VERSIONS: &[&str] = &[
    "cover", "karaoke", "remix", "live", "sped up", "slowed", "nightcore", "reverb", "8d", "instrumental", "reaction", "tutorial",
    "lesson", "mashup", "bootleg", "edit", "acapella", "loop", "1 hour", "10 hours", "bass boosted", "demo", "tribute", "parody",
    "in the style of", "full album",
];

/// What a title carries that says nothing about which song it is.
const NOISE: &[&str] = &[
    "official music video", "official video", "official audio", "official lyric video", "official visualizer", "lyric video", "lyrics video",
    "music video", "visualizer", "remastered", "remaster", "audio", "video", "lyrics", "hd", "hq", "4k", "explicit",
];

fn has(text: &str, phrase: &str) -> bool {
    format!(" {text} ").contains(&format!(" {phrase} "))
}

/// `title` already [plain]. Its guests go too: one service names them in the title and the next does not.
fn without_noise(title: &str) -> String {
    let guests = [" feat ", " ft ", " featuring "].iter().filter_map(|g| title.find(g)).min();
    let mut text = format!(" {} ", &title[..guests.unwrap_or(title.len())]);
    for phrase in NOISE {
        text = text.replace(&format!(" {phrase} "), " ");
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Edits between two words, given up on past `most`.
fn distance(a: &str, b: &str, most: usize) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    // Three rows, so two letters swapped -- the commonest slip of all -- is one edit rather than two.
    let mut before = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let changed = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + changed);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut last, row);
    }
    (last[b.len()] <= most).then_some(last[b.len()])
}

/// How well one word of the search is answered by a track's words: 1 exactly, less for a start or a slip.
fn word(wanted: &str, words: &[&str]) -> f64 {
    let letters = wanted.chars().count();
    let slips = if letters >= 8 { 2 } else { usize::from(letters >= 4) };
    words
        .iter()
        .map(|have| {
            if *have == wanted {
                1.0
            } else if letters >= 3 && have.starts_with(wanted) {
                0.85
            } else {
                match distance(wanted, have, slips) {
                    Some(1) => 0.75,
                    Some(_) => 0.55,
                    None => 0.0,
                }
            }
        })
        .fold(0.0, f64::max)
}

/// SoundCloud gives a subscribers' song as half a minute long, which is how long its preview is and not the song.
fn preview_only(track: &Track) -> bool {
    track.provider == Provider::Soundcloud && track.duration_ms == Some(30_000)
}

/// `position` is where the service itself put the track, from 0.
fn score(query: &str, track: &Track, position: usize) -> f64 {
    let title = plain(&track.title);
    let artist = plain(&track.artist);
    let both = format!("{title} {artist}");
    let words: Vec<&str> = both.split(' ').collect();
    let wanted: Vec<&str> = query.split(' ').collect();
    let matched = wanted.iter().map(|w| word(w, &words)).sum::<f64>() / wanted.len() as f64;

    let song = without_noise(&title);
    let mut score = matched * 10.0;
    // The whole of it said: the title alone, or title and artist in either order.
    if song == query {
        score += 2.5;
    } else if [format!("{song} {artist}"), format!("{artist} {song}")].iter().any(|s| s == query) {
        score += 3.0;
    } else {
        // Words in the title nobody asked for make it less likely to be the one.
        let extra = song.split(' ').filter(|w| !wanted.contains(w) && !has(&artist, w)).count();
        score -= (extra as f64 * 0.25).min(1.5);
    }
    // "artist song" found as such: some of the search is who made it, the rest is the title. A re-upload has the
    // artist's name in its title instead, under somebody else's.
    let by: Vec<&str> = artist.split(' ').collect();
    let named = wanted.iter().filter(|w| word(w, &by) >= 0.75).count();
    if named > 0 && named < wanted.len() && wanted.iter().any(|w| has(&song, w)) {
        score += 2.0;
    }
    if preview_only(track) {
        score -= 2.0;
    }
    let versions = VERSIONS.iter().filter(|v| has(&title, v) && !has(query, v)).count();
    score -= versions.min(2) as f64 * 2.0;
    if track.duration_ms.is_some_and(|ms| ms > 15 * 60_000) && !["mix", "album", "hour", "hours", "set", "podcast"].iter().any(|w| has(query, w)) {
        score -= 2.0;
    }
    // The service has its own good idea of what was meant, and so have everybody who played it.
    score += 2.0 / (1.0 + position as f64 * 0.35);
    score += (track.plays.unwrap_or(0).max(1) as f64).log10() * 0.12;
    score
        + match track.provider {
            Provider::YoutubeMusic => 1.2,
            Provider::Soundcloud => 0.2,
            Provider::Youtube => 0.0,
        }
}

/// The song itself, whoever it was found with: "Daft Punk - Around the World (Official Video)" by Daft Punk and
/// "Around the World" by Daft Punk are one.
fn song_of(track: &Track) -> (String, String) {
    let artist = plain(track.artist.trim_end_matches(" - Topic"));
    let title = without_noise(&plain(&track.title));
    let title = title.strip_prefix(&format!("{artist} ")).unwrap_or(&title).to_owned();
    (title, artist)
}

pub fn same(a: &Track, b: &Track) -> bool {
    let length = |t: &Track| t.duration_ms.filter(|_| !preview_only(t));
    let close = match (length(a), length(b)) {
        (Some(x), Some(y)) => x.abs_diff(y) <= 4_000,
        _ => true,
    };
    close && song_of(a) == song_of(b)
}

/// `lists` are the services' answers, each in the service's own order.
pub fn rank(query: &str, lists: &[Vec<Track>]) -> Vec<Track> {
    let query = plain(query);
    let mut scored: Vec<(f64, &Track)> =
        lists.iter().flat_map(|list| list.iter().enumerate().map(|(at, t)| (score(&query, t, at), t))).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut ranked: Vec<Track> = Vec::new();
    for (_, track) in scored {
        match ranked.iter_mut().find(|kept| same(kept, track)) {
            Some(kept) if kept.url != track.url => kept.also.push(track.url.clone()),
            Some(_) => {}
            None => ranked.push(track.clone()),
        }
    }
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(provider: Provider, title: &str, artist: &str, seconds: u64) -> Track {
        Track {
            provider,
            url: format!("https://x/{}/{title}/{artist}", provider.name()),
            title: title.into(),
            artist: artist.into(),
            duration_ms: Some(seconds * 1000),
            artwork: None,
            plays: None,
            also: vec![],
        }
    }

    fn first(query: &str, list: Vec<Track>) -> String {
        rank(query, &[list])[0].title.clone()
    }

    #[test]
    fn the_song_beats_its_other_versions_unless_one_is_named() {
        let list = || {
            vec![
                track(Provider::YoutubeMusic, "Creep (Live)", "Radiohead", 250),
                track(Provider::YoutubeMusic, "Creep (Karaoke Version)", "Sing King", 240),
                track(Provider::YoutubeMusic, "Creep", "Radiohead", 239),
            ]
        };
        assert_eq!(first("creep radiohead", list()), "Creep");
        assert_eq!(first("radiohead creep live", list()), "Creep (Live)");
        assert_eq!(first("creep karaoke", list()), "Creep (Karaoke Version)");
    }

    #[test]
    fn slips_accents_and_punctuation_are_forgiven() {
        let list = || {
            vec![
                track(Provider::YoutubeMusic, "Something Else", "Somebody", 200),
                track(Provider::YoutubeMusic, "Déjà Vu", "Beyoncé", 240),
                track(Provider::YoutubeMusic, "Don't Stop Me Now", "Queen", 209),
            ]
        };
        assert_eq!(first("deja vu beyonce", list()), "Déjà Vu");
        assert_eq!(first("dont stpo me now", list()), "Don't Stop Me Now");
    }

    #[test]
    fn one_song_is_listed_once_with_the_others_to_fall_back_on() {
        let ranked = rank(
            "daft punk around the world",
            &[
                vec![track(Provider::YoutubeMusic, "Around the World", "Daft Punk", 430)],
                vec![track(Provider::Soundcloud, "Around the World", "Daft Punk", 429)],
                vec![
                    track(Provider::Youtube, "Daft Punk - Around The World (Official Video)", "Daft Punk", 432),
                    track(Provider::Youtube, "Around the World", "Daft Punk", 240),
                ],
            ],
        );
        assert_eq!(ranked.len(), 2, "{ranked:?}");
        assert_eq!(ranked[0].provider, Provider::YoutubeMusic);
        assert_eq!(ranked[0].also.len(), 2);
    }

    #[test]
    fn a_preview_gives_way_to_the_song() {
        let ranked = rank(
            "the fate of ophelia",
            &[
                vec![track(Provider::Soundcloud, "The Fate of Ophelia", "Taylor Swift", 30)],
                vec![track(Provider::Youtube, "The Fate of Ophelia", "Taylor Swift", 227)],
            ],
        );
        assert_eq!((ranked.len(), ranked[0].provider), (1, Provider::Youtube));
    }

    #[test]
    fn the_artist_beats_a_re_upload_naming_them() {
        let list = vec![
            track(Provider::YoutubeMusic, "Nujabes - Feather", "Denis Medvedev 3", 175),
            track(Provider::YoutubeMusic, "Feather (feat. Cise Starr & Akin)", "Nujabes", 175),
        ];
        assert_eq!(first("nujabes feather", list), "Feather (feat. Cise Starr & Akin)");
    }

    #[test]
    fn writing_other_than_latin_is_searched_too() {
        let list = vec![track(Provider::YoutubeMusic, "Other", "X", 200), track(Provider::YoutubeMusic, "夜に駆ける", "YOASOBI", 260)];
        assert_eq!(first("夜に駆ける", list), "夜に駆ける");
    }

    #[test]
    fn a_swap_is_one_slip() {
        assert_eq!(distance("stpo", "stop", 1), Some(1));
        assert_eq!(distance("world", "wrd", 1), None);
    }

    #[test]
    fn an_empty_search_does_not_break() {
        assert!(rank("  ", &[]).is_empty());
        rank("!!!", &[vec![track(Provider::Youtube, "!!!", "", 1)]]);
    }
}
