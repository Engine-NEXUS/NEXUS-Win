//! Which song did the user ask for? Picks one title from a list of candidates (a catalogue search, or the titles
//! Spotify shows) using every reading of the request, the way large assistants do (research 12, 2026-12-10):
//! several readings instead of one transcript, matching by spelling rule AND by sound, agreement between readings,
//! and priors (the owner's own names, popularity). It only picks when the winner is clearly ahead; otherwise it says
//! it is unsure, so a wrong song is never played on a guess. Pure: no network, no windows.

use crate::media_player::{fold_spelling, play_match_score};

/// One song that could be meant.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub title: String,
    pub artist: String,
    /// 0..1, how popular (1 = the most popular in the list). 0 when unknown.
    pub popularity: f32,
    /// The owner has played it or has it in their library.
    pub known: bool,
}

/// One way the request was heard: the English transcript's song words, or a Hindi/Telugu re-reading in English
/// letters. `weight` lets the main reading count more.
#[derive(Debug, Clone)]
pub(crate) struct Reading {
    pub text: String,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Choice {
    /// Clearly this one.
    Pick { index: usize, score: f32, margin: f32 },
    /// Two or more are close: ask, or show them.
    Unsure { best: Vec<usize> },
    /// Nothing is close enough.
    Nothing,
}

/// A pick needs at least this score...
pub(crate) const PICK_AT: f32 = 0.62;
/// ...and this lead over the best DIFFERENT title.
pub(crate) const PICK_MARGIN: f32 = 0.08;
/// Below this nothing is offered.
pub(crate) const UNSURE_AT: f32 = 0.45;
/// A reading votes for its best title only when it names it at least this well.
pub(crate) const VOTE_AT: f32 = 0.75;
/// How much a unanimous vote adds.
pub(crate) const VOTE_WEIGHT: f32 = 0.2;

/// The song part of a title: "Kesariya (From \"Brahmastra\")" -> "Kesariya", "Pal - Unplugged" -> "Pal". Pure.
pub(crate) fn base_title(title: &str) -> String {
    let t = title.split(['(', '[']).next().unwrap_or(title);
    let t = t.split(" - ").next().unwrap_or(t);
    let t = t.split(" feat").next().unwrap_or(t);
    t.trim().to_string()
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How alike two phrases sound, 0..1 (1 = the same sounds), with spelling folded first so "kabhi"/"kabi" or
/// "shrivalli"/"srivalli" cost nothing. Pure.
pub(crate) fn sound_similarity(a: &str, b: &str) -> f32 {
    let (fa, fb) = (fold_spelling(&norm(a)), fold_spelling(&norm(b)));
    if fa.is_empty() || fb.is_empty() {
        return 0.0;
    }
    if fa.replace(' ', "") == fb.replace(' ', "") {
        return 1.0;
    }
    let (pa, pb) = (crate::sound_match::phrase_phones(&fa), crate::sound_match::phrase_phones(&fb));
    if pa.len() < 2 || pb.len() < 2 {
        return 0.0;
    }
    let d = crate::sound_match::phoneme_distance(&pa, &pb) / pa.len().max(pb.len()) as f32;
    (1.0 - d).clamp(0.0, 1.0)
}

/// How well one reading names one title, 0..1: the spelling rule (whole title or its first words) or the sound,
/// whichever is stronger; sound alone is trusted a little less. Pure.
pub(crate) fn reading_score(reading: &str, title: &str) -> f32 {
    let base = base_title(title);
    let text = play_match_score(&base, reading).max(play_match_score(title, reading)) as f32 / 100.0;
    let sound = sound_similarity(reading, &base) * 0.92;
    text.max(sound)
}

/// Score every candidate against all readings and decide. Pure.
pub(crate) fn resolve(readings: &[Reading], candidates: &[Candidate]) -> Choice {
    let readings: Vec<&Reading> = readings.iter().filter(|r| !norm(&r.text).is_empty()).collect();
    if readings.is_empty() || candidates.is_empty() {
        return Choice::Nothing;
    }
    let total_weight: f32 = readings.iter().map(|r| r.weight).sum();
    // per[c][r]: how well reading r names candidate c
    let per: Vec<Vec<f32>> = candidates.iter().map(|c| readings.iter().map(|r| reading_score(&r.text, &c.title)).collect()).collect();
    // Each reading votes for its own best title when that is a clear name for it (measured 2026-12-11: English
    // heard "Hawaii", an exact real title, while the Hindi and Telugu readings both named "Hawayein"; an average
    // alone was a tie, two agreeing readings must win).
    let mut votes = vec![0.0f32; candidates.len()];
    for (ri, r) in readings.iter().enumerate() {
        let (ci, s) = per.iter().enumerate().map(|(ci, row)| (ci, row[ri])).fold((0, 0.0f32), |acc, x| if x.1 > acc.1 { x } else { acc });
        if s >= VOTE_AT {
            votes[ci] += r.weight;
        }
    }
    let mut scored: Vec<(usize, f32)> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mean = readings.iter().zip(&per[i]).map(|(r, s)| r.weight * s).sum::<f32>() / total_weight;
            let mut s = mean + VOTE_WEIGHT * votes[i] / total_weight;
            if c.known {
                s += 0.06;
            }
            s += 0.04 * c.popularity.clamp(0.0, 1.0);
            (i, s)
        })
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (best_i, best) = scored[0];
    if best < UNSURE_AT {
        return Choice::Nothing;
    }
    let best_base = fold_spelling(&norm(&base_title(&candidates[best_i].title)));
    // The runner-up is the best DIFFERENT title: the same song by another artist or a remix is not a rival.
    let runner = scored
        .iter()
        .skip(1)
        .find(|(i, _)| fold_spelling(&norm(&base_title(&candidates[*i].title))) != best_base)
        .map(|(_, s)| *s)
        .unwrap_or(0.0);
    let margin = best - runner;
    if best >= PICK_AT && margin >= PICK_MARGIN {
        return Choice::Pick { index: best_i, score: best, margin };
    }
    let best: Vec<usize> = scored.iter().take_while(|(_, s)| *s >= UNSURE_AT && best - *s < PICK_MARGIN.max(0.12)).map(|(i, _)| *i).take(3).collect();
    Choice::Unsure { best }
}

/// Live, by hand, and NOT on Spotify: how well the old matching and this resolver pick the song, on readings of
/// computer voices against an open catalogue (MusicBrainz, CC0). Readings are recorded once into
/// `NEXUS_READINGS` (JSON) and reused; the catalogue is `NEXUS_CATALOGUE` (JSON list of {title, artist}).
/// `$env:APPDATA=<empty dir>; with_groq_key.ps1 <test exe> live_resolver_measurement --ignored --nocapture`.
#[cfg(all(test, target_os = "windows"))]
mod measurement {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
    struct Heard {
        english: String,
        query: String,
        others: Vec<String>,
    }

    /// The old way: the English reading's words only, a title that IS or STARTS WITH them, first wins.
    fn old_pick(query: &str, catalogue: &[Candidate]) -> Option<usize> {
        let names: Vec<String> = catalogue.iter().map(|c| format!("Play {}", c.title)).collect();
        crate::media_player::best_play_button(&names, query)
    }

    /// What a catalogue search would return for these readings: the closest titles to each reading.
    fn search_pool(readings: &[Reading], catalogue: &[Candidate], per_reading: usize) -> Vec<Candidate> {
        let mut keep: BTreeMap<usize, ()> = BTreeMap::new();
        for r in readings {
            let mut s: Vec<(usize, f32)> = catalogue.iter().enumerate().map(|(i, c)| (i, reading_score(&r.text, &c.title))).collect();
            s.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            for (i, _) in s.into_iter().take(per_reading) {
                keep.insert(i, ());
            }
        }
        keep.keys().map(|i| catalogue[*i].clone()).collect()
    }

    fn same(a: &str, b: &str) -> bool {
        let (x, y) = (fold_spelling(&norm(&base_title(a))), fold_spelling(&norm(&base_title(b))));
        !y.is_empty() && x.replace(' ', "") == y.replace(' ', "")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "calls Groq and an online voice; run by hand"]
    async fn live_resolver_measurement() {
        let cat_path = std::env::var("NEXUS_CATALOGUE").expect("NEXUS_CATALOGUE");
        let read_path = std::env::var("NEXUS_READINGS").expect("NEXUS_READINGS");
        let raw: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&cat_path).unwrap()).unwrap();
        let catalogue: Vec<Candidate> = raw
            .iter()
            .filter_map(|v| Some(Candidate { title: v.get("title")?.as_str()?.to_string(), artist: v.get("artist").and_then(|a| a.as_str()).unwrap_or("").to_string(), popularity: 0.0, known: false }))
            .collect();
        let mut cache: BTreeMap<String, Heard> =
            std::fs::read_to_string(&read_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let key = std::env::var("GROQ_API_KEY").unwrap_or_default();
        let client = crate::stt::shared_client();
        let songs = crate::media_player::test_songs();
        let (mut covered, mut missing) = (0, Vec::new());
        let mut tally: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for (pass, native) in [("A", false), ("B", true)] {
            for (i, (lang, title, script)) in songs.iter().enumerate() {
                if !catalogue.iter().any(|c| same(&c.title, title)) {
                    if pass == "A" {
                        missing.push(title.to_string());
                    }
                    continue;
                }
                if pass == "A" {
                    covered += 1;
                }
                let k = format!("{pass}|{title}");
                // Entries recorded while Groq refused calls (free limit: 20 a minute) are empty: record them again.
                let stale = cache.get(&k).is_some_and(|h| h.english.trim().is_empty() || h.others.is_empty());
                let heard = match cache.get(&k).filter(|_| !(stale && !key.is_empty())) {
                    Some(h) => h.clone(),
                    None => {
                        // three calls per clip: one clip every 10 s stays under the free limit
                        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                        assert!(!key.is_empty(), "readings missing for {k} and no GROQ_API_KEY");
                        let nat = if *lang == "hi" { if i % 2 == 0 { "hi-IN-MadhurNeural" } else { "hi-IN-SwaraNeural" } } else if i % 2 == 0 { "te-IN-MohanNeural" } else { "te-IN-ShrutiNeural" };
                        let parts: Vec<(String, &str)> = if native {
                            vec![("Play".to_string(), "en-IN-NeerjaNeural"), (script.to_string(), nat)]
                        } else {
                            vec![(format!("Play {title}"), "en-IN-NeerjaNeural")]
                        };
                        let samples = crate::media_player::speech_for_test(&parts, 1.0).await.expect("voice");
                        let prompt = crate::vocabulary::prompt().or(Some(crate::stt_groq::NEUTRAL_DECODER_PROMPT));
                        let mut english = String::new();
                        for attempt in 0..4 {
                            match crate::stt_groq::transcribe_with_groq(&samples, &key, &client, prompt).await {
                                Ok(t) => {
                                    english = t;
                                    break;
                                }
                                Err(e) => {
                                    println!("    english reading failed ({e}); retry {}", attempt + 1);
                                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                                }
                            }
                        }
                        let query = match crate::intent_parser::parse_deterministic(&english).map(|r| r.intent) {
                            Some(crate::intent_parser::ParsedIntent::PlayMusic { query: Some(q), .. }) => q,
                            _ => String::new(),
                        };
                        let mut others = crate::stt::reheard_names_of(&samples, &key).await;
                        if others.is_empty() {
                            tokio::time::sleep(std::time::Duration::from_secs(12)).await;
                            others = crate::stt::reheard_names_of(&samples, &key).await;
                        }
                        let h = Heard { english, query, others };
                        cache.insert(k.clone(), h.clone());
                        std::fs::write(&read_path, serde_json::to_string_pretty(&cache).unwrap()).unwrap();
                        h
                    }
                };
                // old way
                let old = if heard.query.is_empty() { "not-a-play" } else {
                    match old_pick(&heard.query, &catalogue) {
                        Some(j) if same(&catalogue[j].title, title) => "right",
                        Some(_) => "wrong",
                        None => "nothing",
                    }
                };
                // new way: the English query (or, if it was not a play, nothing) plus the re-readings
                let mut readings = Vec::new();
                if !heard.query.is_empty() {
                    readings.push(Reading { text: heard.query.clone(), weight: 1.0 });
                }
                for o in &heard.others {
                    readings.push(Reading { text: o.clone(), weight: 1.0 });
                }
                let pool = search_pool(&readings, &catalogue, 15);
                let new = match resolve(&readings, &pool) {
                    Choice::Pick { index, .. } if same(&pool[index].title, title) => "right",
                    Choice::Pick { index, .. } => {
                        println!("    picked {:?} by {:?}", pool[index].title, pool[index].artist);
                        "wrong"
                    }
                    Choice::Unsure { best } if best.iter().any(|j| same(&pool[*j].title, title)) => "unsure-has-it",
                    Choice::Unsure { .. } => "unsure-without",
                    Choice::Nothing => "nothing",
                };
                *tally.entry(("old", old)).or_default() += 1;
                *tally.entry(("new", new)).or_default() += 1;
                println!("{pass} {lang} {title:30} old={old:10} new={new:15} heard {:?} others {:?}", heard.query, heard.others);
            }
        }
        println!("==== catalogue {} titles; test songs in it: {covered}; missing: {missing:?}", catalogue.len());
        for side in ["old", "new"] {
            let line: Vec<String> = tally.iter().filter(|((s, _), _)| *s == side).map(|((_, o), n)| format!("{o} {n}")).collect();
            println!("{side}: {}", line.join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cands(titles: &[&str]) -> Vec<Candidate> {
        titles.iter().map(|t| Candidate { title: t.to_string(), artist: String::new(), popularity: 0.0, known: false }).collect()
    }
    fn r(t: &str, w: f32) -> Reading {
        Reading { text: t.into(), weight: w }
    }

    #[test]
    fn the_base_title_drops_what_spotify_adds() {
        assert_eq!(base_title("Kesariya (From \"Brahmastra\")"), "Kesariya");
        assert_eq!(base_title("Pal - Unplugged"), "Pal");
        assert_eq!(base_title("Husn"), "Husn");
    }

    #[test]
    fn an_exact_title_is_picked() {
        let c = cands(&["Tum Hi Ho", "Tum Se Hi", "Tum Hi Ho Bandhu"]);
        assert!(matches!(resolve(&[r("tum hi ho", 1.0)], &c), Choice::Pick { index: 0, .. }));
    }

    #[test]
    fn another_spelling_is_picked() {
        let c = cands(&["Srivalli", "Saami Saami", "Oo Antava Oo Oo Antava"]);
        assert!(matches!(resolve(&[r("shrivalli", 1.0)], &c), Choice::Pick { index: 0, .. }));
    }

    #[test]
    fn the_hindi_and_telugu_readings_outvote_an_english_mishearing() {
        // English heard "Hawaii" (a real but wrong song); the Hindi and Telugu readings both say "havaayein".
        let c = cands(&["Hawaii", "Hawayein", "Hai Apna Dil"]);
        let readings = [r("hawaii", 1.0), r("havaayein", 1.0), r("havayen", 1.0)];
        assert!(matches!(resolve(&readings, &c), Choice::Pick { index: 1, .. }), "{:?}", resolve(&readings, &c));
    }

    #[test]
    #[ignore = "prints scores; run by hand when tuning"]
    fn print_scores() {
        for (a, b) in [("hawaii", "Hawaii"), ("hawaii", "Hawayein"), ("havaayein", "Hawaii"), ("havaayein", "Hawayein"), ("havayen", "Hawaii"), ("havayen", "Hawayein"), ("havayen", "Hai Apna Dil")] {
            println!("{a:12} {b:12} {:.3}", reading_score(a, b));
        }
    }

    #[test]
    fn the_same_song_twice_is_not_a_rival() {
        let c = cands(&["Kesariya", "Kesariya (From \"Brahmastra\")", "Kesari"]);
        assert!(matches!(resolve(&[r("kesariya", 1.0)], &c), Choice::Pick { .. }));
    }

    #[test]
    fn nothing_close_is_nothing() {
        let c = cands(&["Tum Hi Ho", "Channa Mereya"]);
        assert_eq!(resolve(&[r("bohemian rhapsody", 1.0)], &c), Choice::Nothing);
        assert_eq!(resolve(&[], &c), Choice::Nothing);
        assert_eq!(resolve(&[r("tum hi ho", 1.0)], &[]), Choice::Nothing);
    }

    #[test]
    fn husn_never_becomes_husna_on_spelling() {
        let c = cands(&["Husna", "Husn"]);
        assert!(matches!(resolve(&[r("husn", 1.0)], &c), Choice::Pick { index: 1, .. }));
    }

    #[test]
    fn a_known_name_breaks_a_near_tie() {
        let mut c = cands(&["Pal", "Pal Pal"]);
        c[1].known = true;
        // "pal pal" exactly: the known one is also the exact one
        assert!(matches!(resolve(&[r("pal pal", 1.0)], &c), Choice::Pick { index: 1, .. }));
    }
}
