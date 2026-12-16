//! Cross-platform Universal Music & Media Controller.
//!
//! Controls music playback and opens media players across macOS and Windows:
//! - macOS (MacBook): Native AppleScript (`osascript`) controls for both Apple Music
//!   (`tell application "Music"`) and Spotify (`tell application "Spotify"`).
//! - Windows: Win32 multimedia virtual key dispatch (`VK_MEDIA_*`), protocol
//!   deep links (`spotify:`, `applemusic:`), and native process activation.
//! - Linux: MPRIS D-Bus interface via `crate::mpris`.


#[cfg(not(target_os = "windows"))]
use std::process::Command;
/// Canonical music player identifiers.
pub const PLAYER_SPOTIFY: &str = "spotify";
pub const PLAYER_APPLE_MUSIC: &str = "apple_music";
/// YouTube in the default browser ("play X on YouTube", "YouTube Music" too).
pub const PLAYER_YOUTUBE: &str = "youtube";
/// What NEXUS says when the music has started (owner, 2026-12-09: "let it say just done sir"). Failures still say
/// what went wrong and what to do.
pub const DONE: &str = "Done, sir.";

/// Set when the last "play X" found no song matching X (not cancelled, not a refusal). The orchestrator then tries
/// the name once more as re-read in Hindi and Telugu (research 11, step 2). Play requests run one at a time.
static LAST_NOT_FOUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Did the last play request find nothing matching its title?
pub(crate) fn last_play_not_found() -> bool {
    LAST_NOT_FOUND.load(std::sync::atomic::Ordering::SeqCst)
}

/// Normalize player name from natural speech / input to canonical ID.
pub fn normalize_player_name(raw: &str) -> &str {
    let lower = raw.trim().to_lowercase();
    if lower.contains("youtube") || lower.contains("you tube") {
        PLAYER_YOUTUBE
    } else if lower.contains("apple") || lower.contains("music") || lower.contains("itunes") {
        PLAYER_APPLE_MUSIC
    } else {
        PLAYER_SPOTIFY
    }
}

/// Resolve which player to use:
/// 1. Explicitly requested player (e.g. from "on Spotify" / "on Apple Music")
/// 2. User's saved preference in settings.json (`defaultMusicPlayer`)
/// 3. Default fallback: "spotify"
pub fn resolve_player(requested: Option<&str>) -> String {
    if let Some(r) = requested {
        return normalize_player_name(r).to_string();
    }

    // Try reading default from local settings.json
    if let Some(config_dir) = dirs_next::data_dir() {
        let settings_path = config_dir.join(crate::app_dirs::APP_ID).join("settings.json");
        if let Ok(content) = std::fs::read_to_string(&settings_path) {
            if let Some(p) = player_from_settings(&content) {
                return p;
            }
        }
    }

    PLAYER_SPOTIFY.to_string()
}

/// The saved `defaultMusicPlayer`, if the settings text has a usable one. Pure.
fn player_from_settings(content: &str) -> Option<String> {
    let val = serde_json::from_str::<serde_json::Value>(content).ok()?;
    let p = val.get("defaultMusicPlayer")?.as_str()?;
    if p.trim().is_empty() {
        return None;
    }
    Some(normalize_player_name(p).to_string())
}

/// Percent-encode everything except unreserved characters, so a spoken title can never add shell or URL syntax
/// (`R&B`, `rock & roll`, `50% off`, `a;b`). Pure.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.trim().bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn spotify_search_uri(query: &str) -> String {
    format!("spotify:search:{}", encode_component(query))
}

pub fn apple_music_search_url(query: &str) -> String {
    format!("https://music.apple.com/search?term={}", encode_component(query))
}

pub fn youtube_results_url(query: &str) -> String {
    format!("https://www.youtube.com/results?search_query={}", encode_component(query))
}

/// The words after "play" when they name something, or `None` when they only say "some music" ("the music for me",
/// "some songs", "something good"): then there is nothing to search for and NEXUS resumes the player instead. Pure.
pub(crate) fn real_query(query: Option<&str>) -> Option<String> {
    let q = query?.trim().trim_end_matches(['.', '!', '?', ',']).trim();
    const FILLER: &[&str] = &[
        "the", "a", "an", "some", "any", "music", "song", "songs", "track", "tracks", "for", "me", "please", "something",
        "good", "nice", "play", "to", "listen", "my", "now", "us", "of",
    ];
    if q.split_whitespace().all(|w| FILLER.contains(&w.to_lowercase().as_str())) {
        None
    } else {
        Some(q.to_string())
    }
}

// ─── Choosing what to press: pure, so every case is a unit test ─────────────────────────────────────────────

/// Lower case, letters and digits only, single spaces.
fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// "Play Husn by Anuv Jain" -> "Husn by Anuv Jain". Spotify names every play button "Play <title>"; the player bar's
/// own button is just "Play" and is not a title.
pub(crate) fn play_button_title(name: &str) -> Option<&str> {
    let t = name.trim().strip_prefix("Play ")?.trim();
    (!t.is_empty()).then_some(t)
}

/// How well a play-button title answers what was asked: 0 = not at all. The exact title wins over a title that only
/// starts with the words ("Husn" beats "Husn X Choo Lo" and "Let Her Go x Husn"). Pure.
pub(crate) fn play_match_score(title: &str, query: &str) -> u32 {
    let t = norm(title);
    let q = norm(query);
    let q = q.strip_prefix("my ").unwrap_or(&q).to_string();
    if t.is_empty() || q.is_empty() {
        return 0;
    }
    let (q_song, q_artist) = match q.split_once(" by ") {
        Some((s, a)) => (s.to_string(), Some(a.to_string())),
        None => (q.clone(), None),
    };
    let t_song = t.split(" by ").next().unwrap_or(&t).to_string();
    if t == q || t_song == q {
        return 100;
    }
    if t_song == q_song {
        return if q_artist.as_ref().is_some_and(|a| t.contains(a.as_str())) { 95 } else { 90 };
    }
    if t.starts_with(&format!("{q} ")) {
        return 70;
    }
    // The same words in another spelling. Hindi and Telugu titles have no one English spelling ("Tum Hee Ho" /
    // "Tum Hi Ho", "Shrivalli" / "Srivalli", "Samaja Varagamana" / "Samajavaragamana"), and the recogniser picks
    // one of them. Compared after `fold_spelling`, still as the WHOLE title or its first words, never a part.
    let (ft, fq_song) = (fold_spelling(&t_song), fold_spelling(&q_song));
    if !fq_song.is_empty() {
        if ft == fq_song {
            return if q_artist.as_ref().is_some_and(|a| fold_spelling(&t).contains(&fold_spelling(a))) { 89 } else { 88 };
        }
        if ft.replace(' ', "") == fq_song.replace(' ', "") {
            return 86;
        }
        if fold_spelling(&t).starts_with(&format!("{fq_song} ")) {
            return 70;
        }
    }
    // No "the title merely contains the words" rule: owner's log 2026-12-09, "Kesariya" heard as "case area" played
    // the podcast "Case 53: The East Area Rapist". A title must BE the words or START with them.
    0
}

/// Should this play go to YouTube because Spotify is missing? Only "play" for Spotify (asked for or the default);
/// "open Spotify" still says it is not installed. Pure.
pub(crate) fn plays_on_youtube_instead(action: &str, player: &str, spotify_installed: bool) -> bool {
    action == "play" && player == PLAYER_SPOTIFY && !spotify_installed
}

/// One spelling for the many ways a Hindi or Telugu word is written in English letters, word by word (input already
/// `norm`ed). Rules, not a song list, so any title is covered: "ph" = "f", "w" = "v", "z" = "j", "q" = "k"; the
/// breathy h after a consonant goes ("bh", "kh", "sh", "th" ...: "kabhi" = "kabi", "shree" = "sree"); "ee" = "i" and
/// "oo" = "u"; then any doubled letter is one ("aa", "ll", "tt"). A single final vowel is kept, so "husn" and "husna"
/// stay different songs. Pure.
pub(crate) fn fold_spelling(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let w = w.replace("ph", "f").replace('w', "v").replace('z', "j").replace('q', "k").replace("ck", "k");
            let mut out = String::with_capacity(w.len());
            let mut prev: Option<char> = None;
            for c in w.chars() {
                if c == 'h' && prev.is_some_and(|p| "kgcjtdpbs".contains(p)) {
                    continue; // aspiration
                }
                out.push(c);
                prev = Some(c);
            }
            let out = out.replace("ee", "i").replace("oo", "u");
            let mut folded = String::with_capacity(out.len());
            for c in out.chars() {
                if folded.ends_with(c) {
                    continue;
                }
                folded.push(c);
            }
            // The endings "-iya", "-eya", "-ia", "-ea" are one sound written four ways (Mereya / Meriya / Meria,
            // Chaleya / Chaliya, Kesariya / Kesaria).
            for end in ["iya", "eya", "ia", "ea"] {
                if folded.len() > end.len() + 1 && folded.ends_with(end) {
                    folded.truncate(folded.len() - end.len());
                    folded.push_str("ia");
                    break;
                }
            }
            folded
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Which of these buttons to press for this request: the best score of at least 70, the first one on ties (Spotify
/// lists its top result first). Pure. Used by the tests only: the live path needs the score too (`best_play_button_scored`).
#[cfg(test)]
pub(crate) fn best_play_button(names: &[String], query: &str) -> Option<usize> {
    best_play_button_scored(names, query).map(|(i, _)| i)
}

/// [`best_play_button`] with the winning score. Order: the same title (score 86 and up) before a title that only
/// starts with the words (70); within each, a SONG ROW ("Play Kesariya by Pritam, Arijit Singh") before a card
/// ("Play Kesariya": top result, album or playlist). Measured 2026-12-10: pressing the card "Play Tum Hi Ho" started
/// "Gerua" (a playlist of that name). Pure.
pub(crate) fn best_play_button_scored(names: &[String], query: &str) -> Option<(usize, u32)> {
    let mut best: Option<(usize, u32, (u8, u8, u32))> = None;
    for (i, name) in names.iter().enumerate() {
        let Some(title) = play_button_title(name) else { continue };
        let s = play_match_score(title, query);
        if s < 70 {
            continue;
        }
        let row = u8::from(title.contains(" by "));
        let rank = (u8::from(s >= 86), row, s);
        if best.as_ref().map_or(true, |(_, _, b)| rank > *b) {
            best = Some((i, s, rank));
        }
    }
    best.map(|(i, s, _)| (i, s))
}

/// Is Spotify's page the search for these words? Its page is named "Search for kesariya | Spotify" (spaces shown as
/// "+"). Button names cannot tell: the library list and the previous page have "Play <title>" buttons too. Pure.
pub(crate) fn page_is_search_for(page: &str, query: &str) -> bool {
    let Some(rest) = page.strip_prefix("Search for ") else { return false };
    let searched = rest.rsplit_once(" | Spotify").map(|(q, _)| q).unwrap_or(rest).replace('+', " ");
    let q = norm(query);
    !q.is_empty() && norm(&searched) == q
}

/// When no title has the words: the play button whose title SOUNDS like them ("host no" -> "Husn"), through the
/// sound matcher's own limits (close enough, and clearly ahead of any other title). Leading "a"/"the" are dropped
/// because the recogniser adds them ("play a host no"). Measured on the owner's mishearings 2026-12-09: "host no" and
/// "hussin" -> Husn; "a post note", "bohemian rhapsody", "kesariya" on that page -> nothing. Pure.
pub(crate) fn sound_alike_play_button(names: &[String], query: &str) -> Option<usize> {
    let q = norm(query);
    let q = ["a ", "an ", "the "].iter().find_map(|p| q.strip_prefix(p)).unwrap_or(&q).to_string();
    let titles: Vec<(usize, String)> = names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| play_button_title(n).map(|t| (i, t.split(" by ").next().unwrap_or(t).trim().to_string())))
        .collect();
    let index = crate::sound_match::PhoneticIndex::new(titles.iter().map(|(_, t)| (t.clone(), t.to_lowercase())));
    let hit = index.nearest(&q)?;
    titles.iter().find(|(_, t)| *t == hit.label).map(|(i, _)| *i)
}

/// The first real video on a YouTube results page: (video id, title). Ads, Shorts and playlists use other renderer
/// names and are skipped; the id is checked to be exactly 11 safe characters so it can only form a watch address. Pure.
pub(crate) fn first_youtube_video(html: &str) -> Option<(String, String)> {
    const MARK: &str = "\"videoRenderer\":{\"videoId\":\"";
    let mut rest = html;
    while let Some(pos) = rest.find(MARK) {
        let after = &rest[pos + MARK.len()..];
        rest = after;
        let b = after.as_bytes();
        if b.len() < 12 || !b[..11].iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_') || b[11] != b'"' {
            continue;
        }
        let id = after[..11].to_string();
        let window = &after[..after.len().min(4000)];
        let title = window
            .find("\"title\":{\"runs\":[{\"text\":\"")
            .and_then(|p| json_string_at(&window[p + "\"title\":{\"runs\":[{\"text\":".len()..]))
            .unwrap_or_default();
        return Some((id, title));
    }
    None
}

/// Read one JSON string literal from the start of `s` (which begins with its opening quote).
fn json_string_at(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return serde_json::from_str::<String>(&s[..=i]).ok(),
            _ => i += 1,
        }
    }
    None
}

/// Find the first video for a search and open it, so it starts playing. If YouTube can't be read, open the results
/// page and say so rather than claiming it plays.
async fn youtube_play(query: Option<&str>, generation: u64) -> Result<String, String> {
    let Some(q) = query else {
        open::that("https://www.youtube.com").map_err(|e| format!("I couldn't open YouTube, sir: {e}"))?;
        return Ok("Opened YouTube, sir.".into());
    };
    let found = find_youtube_video(q).await;
    if crate::orchestrator::cancelled_since(generation) {
        return Err("cancelled".into());
    }
    match found {
        Ok((id, title)) => {
            open::that(format!("https://www.youtube.com/watch?v={id}")).map_err(|e| format!("I couldn't open YouTube, sir: {e}"))?;
            let name = if title.is_empty() { q.to_string() } else { title };
            tracing::info!("media_player: youtube '{q}' -> {id} ({name})");
            Ok(DONE.into())
        }
        Err(e) => {
            tracing::warn!("media_player: youtube search for '{q}' failed: {e}");
            open::that(youtube_results_url(q)).map_err(|e| format!("I couldn't open YouTube, sir: {e}"))?;
            Ok(format!("I opened YouTube results for {q}, sir. I couldn't pick a video myself."))
        }
    }
}

async fn find_youtube_video(query: &str) -> Result<(String, String), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .build()
        .map_err(|e| e.to_string())?;
    let html = client
        .get(youtube_results_url(query))
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Cookie", "SOCS=CAI") // skip the EU consent page
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    first_youtube_video(&html).ok_or_else(|| "no video on the results page".to_string())
}

/// What a Windows media request comes to. Pure, so every phrase can be checked without touching the machine.
#[cfg(any(target_os = "windows", test))]
#[derive(Debug, PartialEq)]
enum WinPlan {
    /// Send this media key, then say this.
    Key(u8, String),
    /// Open this address (an app protocol or a web page), then say this.
    Open(String, String),
    /// Spotify desktop: with a title, open its search and press the matching play button; without one, press the
    /// player's own Play button (resume). Falls back to saying what to press when the buttons can't be found.
    SpotifyPlay(Option<String>),
    /// Say this and do nothing.
    Refuse(String),
}

#[cfg(any(target_os = "windows", test))]
const VK_PLAY_PAUSE: u8 = 0xB3;
#[cfg(any(target_os = "windows", test))]
const VK_NEXT: u8 = 0xB0;
#[cfg(any(target_os = "windows", test))]
const VK_PREV: u8 = 0xB1;
#[cfg(any(target_os = "windows", test))]
const VK_STOP: u8 = 0xB2;

#[cfg(any(target_os = "windows", test))]
fn plan_windows(action: &str, query: Option<&str>, player: &str, display: &str, installed: impl Fn(&str) -> bool) -> WinPlan {
    let query = query.map(str::trim).filter(|q| !q.is_empty());
    match action {
        "open" | "launch" => {
            if player == PLAYER_APPLE_MUSIC {
                if installed(PLAYER_APPLE_MUSIC) {
                    WinPlan::Open("applemusic:".into(), format!("Opened {display}, sir."))
                } else {
                    WinPlan::Open("https://music.apple.com".into(), "Apple Music isn't installed, so I opened it in the browser, sir.".into())
                }
            } else if installed(PLAYER_SPOTIFY) {
                WinPlan::Open("spotify:".into(), format!("Opened {display}, sir."))
            } else {
                WinPlan::Refuse("Spotify isn't installed on this PC, sir.".into())
            }
        }
        "play_pause" | "toggle" => WinPlan::Key(VK_PLAY_PAUSE, format!("Toggled playback, sir.")),
        "play" => match query {
            Some(q) if player == PLAYER_SPOTIFY => {
                if installed(PLAYER_SPOTIFY) {
                    WinPlan::SpotifyPlay(Some(q.to_string()))
                } else {
                    WinPlan::Refuse("Spotify isn't installed on this PC, sir.".into())
                }
            }
            // Apple Music: not checked on a machine that has it, so it stays a search and says so.
            Some(q) => WinPlan::Open(apple_music_search_url(q), format!("I opened an Apple Music search for {q}, sir. Press play on the result.")),
            None if player == PLAYER_SPOTIFY && installed(PLAYER_SPOTIFY) => WinPlan::SpotifyPlay(None),
            None => WinPlan::Key(VK_PLAY_PAUSE, format!("Play or pause sent, sir.")),
        },
        "pause" => WinPlan::Key(VK_PLAY_PAUSE, "Pause sent, sir.".into()),
        "next" | "skip" => WinPlan::Key(VK_NEXT, "Skipped to the next track, sir.".into()),
        "previous" | "prev" => WinPlan::Key(VK_PREV, "Back to the previous track, sir.".into()),
        "stop" => WinPlan::Key(VK_STOP, "Stopped, sir.".into()),
        other => WinPlan::Refuse(format!("I don't know the media action {other}, sir.")),
    }
}

/// Display name for user-facing speech and captions.
pub fn player_display_name(player: &str) -> &'static str {
    match normalize_player_name(player) {
        PLAYER_APPLE_MUSIC => "Apple Music",
        PLAYER_YOUTUBE => "YouTube",
        _ => "Spotify",
    }
}

/// Execute a media action across supported platforms.
pub async fn execute_media_action(
    action: &str,
    query: Option<&str>,
    player_opt: Option<&str>,
) -> Result<String, String> {
    let player = resolve_player(player_opt);
    let player_name = player_display_name(&player);

    // NEXUS may have paused the media itself to speak (docs/features/211). Let go of that hold first, so the
    // command and its spoken reply work on the media as the user left it.
    // A play with a title also keeps it paused: resuming the old song first made it play again before the new one
    // (owner: "the old song resumes"), and could make the new song look started when only the old one resumed.
    let keeps_paused = matches!(action, "play_pause" | "toggle" | "pause" | "stop")
        || (action == "play" && real_query(query).is_some());
    let nexus_paused_it = crate::volume::media_command(keeps_paused);
    if nexus_paused_it && matches!(action, "play_pause" | "toggle" | "pause") {
        // The user heard it playing and asked to pause; it is already paused, and a toggle now would start it again.
        tracing::info!("media_player: '{action}' while NEXUS held the media paused; leaving it paused");
        return Ok("Paused, sir.".to_string());
    }

    // The user may cancel (hotkey, a new "Nexus") while this runs: nothing is pressed or opened after that.
    let generation = crate::orchestrator::cancel_generation();
    LAST_NOT_FOUND.store(false, std::sync::atomic::Ordering::SeqCst);
    // "play the music for me" names nothing: resume instead of searching for those words.
    let query_owned = if action == "play" { real_query(query) } else { query.map(str::to_string) };
    let query = query_owned.as_deref();

    tracing::info!(
        "media_player: executing action='{}' query={:?} player='{}' ({})",
        action,
        query,
        player,
        player_name
    );

    if player == PLAYER_YOUTUBE && matches!(action, "play" | "open" | "launch") {
        return youtube_play(if action == "play" { query } else { None }, generation).await;
    }

    // Music plays on Spotify; without the Spotify app on this PC it plays on YouTube instead (owner 2026-12-10:
    // "if Spotify doesn't have a physical app then open YouTube"), and says so once in the reply.
    #[cfg(target_os = "windows")]
    if plays_on_youtube_instead(action, &player, protocol_registered(PLAYER_SPOTIFY)) {
        tracing::info!("media_player: Spotify is not installed; playing {query:?} on YouTube");
        let said = youtube_play(query.or(Some("music")), generation).await?;
        return Ok(if said == DONE { "Spotify isn't installed, sir, so it's playing on YouTube.".to_string() } else { format!("Spotify isn't installed, sir. {said}") });
    }

    #[cfg(target_os = "macos")]
    {
        execute_macos_action(action, query, &player, player_name)
    }

    #[cfg(target_os = "windows")]
    {
        // Pressing Spotify's buttons waits for its window (up to ~8 s): keep that off the async runtime.
        let (action, query, player) = (action.to_string(), query.map(str::to_string), player.clone());
        tokio::task::spawn_blocking(move || execute_windows_action(&action, query.as_deref(), &player, player_name, generation))
            .await
            .map_err(|e| format!("media task failed: {e}"))?
    }

    #[cfg(target_os = "linux")]
    {
        let _ = player_name;
        crate::mpris::send_mpris_command(action).await
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = query;
        Ok(format!("Media {} executed on {player_name}, sir.", action))
    }
}

// ─── macOS AppleScript Implementation ──────────────────────────────────────

#[cfg(target_os = "macos")]
fn execute_macos_action(
    action: &str,
    query: Option<&str>,
    player: &str,
    display: &str,
) -> Result<String, String> {
    let app_name = if player == PLAYER_APPLE_MUSIC {
        "Music"
    } else {
        "Spotify"
    };

    match action {
        "open" | "launch" => {
            let script = format!(r#"tell application "{app_name}" to activate"#);
            run_osascript(&script)?;
            Ok(format!("Opened {display}, sir."))
        }
        "play_pause" | "toggle" => {
            let script = format!(r#"tell application "{app_name}" to playpause"#);
            run_osascript(&script)?;
            Ok(format!("Toggled playback on {display}, sir."))
        }
        "play" => {
            if let Some(q) = query {
                play_track_macos(player, q, display)
            } else {
                let script = format!(r#"tell application "{app_name}" to play"#);
                run_osascript(&script)?;
                Ok(format!("Playing {display}, sir."))
            }
        }
        "pause" => {
            let script = format!(r#"tell application "{app_name}" to pause"#);
            run_osascript(&script)?;
            Ok(format!("Paused {display}, sir."))
        }
        "next" | "skip" => {
            let script = format!(r#"tell application "{app_name}" to next track"#);
            run_osascript(&script)?;
            Ok(format!("Skipped to the next track on {display}, sir."))
        }
        "previous" | "prev" => {
            let script = format!(r#"tell application "{app_name}" to previous track"#);
            run_osascript(&script)?;
            Ok(format!("Playing previous track on {display}, sir."))
        }
        "stop" => {
            let script = if player == PLAYER_APPLE_MUSIC {
                format!(r#"tell application "{app_name}" to stop"#)
            } else {
                format!(r#"tell application "{app_name}" to pause"#)
            };
            run_osascript(&script)?;
            Ok(format!("Stopped {display}, sir."))
        }
        _ => Err(format!("Unknown media action: {action}")),
    }
}

#[cfg(target_os = "macos")]
fn play_track_macos(player: &str, query: &str, display: &str) -> Result<String, String> {
    let escaped = query.replace('"', "\\\"");
    if player == PLAYER_APPLE_MUSIC {
        // Try searching/playing within Music library or opening search
        let script = format!(
            r#"tell application "Music"
                activate
                try
                    play (first track whose name contains "{escaped}")
                on error
                    set sound volume to 75
                    play
                end try
            end tell"#
        );
        run_osascript(&script)?;
        Ok(format!("Playing {} on Apple Music, sir.", query))
    } else {
        // Spotify URI deep-link search & activate
        let encoded = crate::command_executor::urlencoding::encode(query);
        let uri = format!("spotify:search:{encoded}");
        let script = format!(
            r#"tell application "Spotify"
                activate
                open location "{uri}"
                play
            end tell"#
        );
        run_osascript(&script)?;
        Ok(format!("Playing {} on Spotify, sir.", query))
    }
}

#[cfg(target_os = "macos")]
fn run_osascript(script: &str) -> Result<(), String> {
    let output = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .output()
        .map_err(|e| format!("Failed to run osascript: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("AppleScript error: {err}"));
    }
    Ok(())
}

// ─── Windows Implementation ────────────────────────────────────────────────

#[cfg(target_os = "windows")]
fn execute_windows_action(
    action: &str,
    query: Option<&str>,
    player: &str,
    display: &str,
    generation: u64,
) -> Result<String, String> {
    match plan_windows(action, query, player, display, protocol_registered) {
        WinPlan::Key(vk, said) => {
            send_windows_media_key(vk)?;
            Ok(said)
        }
        WinPlan::Open(address, said) => {
            open_address(&address)?;
            Ok(said)
        }
        WinPlan::SpotifyPlay(Some(q)) => {
            // A Spotify that is not answering, or has not taken the last link, gets no new link (they pile up).
            spotify_ui::can_take_a_search()?;
            let working_in = spotify_ui::foreground();
            // One watcher keeps the keyboard in the user's app for the whole play (none when they were in Spotify).
            let keeper = spotify_ui::FocusKeeper::start(working_in);
            let slow_start = spotify_ui::bring_forward_for_search();
            let uri = spotify_search_uri(&q);
            open_address(&uri)?;
            // Spotify sometimes ignores a search link (seen live, three in a row): the matcher sends it again until
            // Spotify's page is the search, alternating between a separate process and the shell.
            let sends = std::cell::Cell::new(0u32);
            let resend = || {
                sends.set(sends.get() + 1);
                if sends.get() % 2 == 1 { open_address_in_new_process(&uri) } else { open_address(&uri) }
            };
            match spotify_ui::press_matching_play(&q, generation, slow_start, resend) {
                Ok(title) => {
                    if let Some(k) = &keeper {
                        k.hand_off();
                    }
                    spotify_ui::to_background(working_in);
                    if let Some(k) = keeper {
                        k.shrink();
                        k.release();
                    }
                    tracing::info!("media_player: playing '{title}' on Spotify");
                    crate::vocabulary::note_played(&title);
                    Ok(DONE.into())
                }
                Err(why) if why == "cancelled" => {
                    if let Some(k) = keeper {
                        k.stop();
                    }
                    tracing::info!("media_player: '{q}' cancelled by the user; nothing pressed");
                    Err(why)
                }
                Err(why) => {
                    // The user has to press play themselves: leave Spotify where it is, in front.
                    if let Some(k) = keeper {
                        k.stop();
                    }
                    tracing::info!("media_player: spotify autoplay for '{q}' not done: {why}");
                    #[cfg(test)]
                    println!("    reason: {why}");
                    // Only a wrong hearing earns the second reading; Spotify not taking the search does not
                    // (live: a correctly heard "kesariya" was replaced with "caseariya").
                    if why.starts_with("no play button matched") && why.contains("results were shown") {
                        LAST_NOT_FOUND.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    Ok(format!("I opened a Spotify search for {q}, sir, but couldn't start it myself. Press play on the result."))
                }
            }
        }
        WinPlan::SpotifyPlay(None) => match (spotify_ui::foreground(), spotify_ui::resume(generation)) {
            (working_in, Ok(spotify_ui::Resume::Started)) => {
                spotify_ui::to_background(working_in);
                Ok(DONE.into())
            }
            (_, Ok(spotify_ui::Resume::AlreadyPlaying)) => Ok("Music is already playing, sir.".into()),
            (_, Err(why)) if why == "cancelled" => {
                tracing::info!("media_player: resume cancelled by the user; nothing pressed");
                Err(why)
            }
            (_, Err(why)) => {
                tracing::info!("media_player: spotify resume by button not done ({why}); sending the play key");
                send_windows_media_key(VK_PLAY_PAUSE)?;
                Ok("Play or pause sent, sir.".into())
            }
        },
        WinPlan::Refuse(said) => Err(said),
    }
}

/// Spotify desktop through Windows UI Automation: its play buttons are named "Play <title>", and the player bar's
/// button is "Play" or "Pause". Pressing them starts music without the Web API (which needs a login and Premium).
#[cfg(target_os = "windows")]
mod spotify_ui {
    use std::time::{Duration, Instant};
    use uiautomation::patterns::{UIInvokePattern, UITogglePattern};
    use uiautomation::types::{ControlType, TreeScope, UIProperty};
    use uiautomation::variants::Variant;
    use uiautomation::{UIAutomation, UIElement};

    /// How long to wait for the search results or the window to appear.
    const WAIT: Duration = Duration::from_secs(8);
    /// Fewer buttons than this: Spotify's window has not finished loading (its full page has 300-400).
    const LOADING_BUTTONS: usize = 30;
    /// The same when Spotify was closed, hidden or minimised a moment ago (starting or waking takes longer).
    const WAIT_SLOW: Duration = Duration::from_secs(20);
    /// The search page may still show the previous results for a moment.
    const SETTLE: Duration = Duration::from_millis(500);
    /// Spotify's page usually changes within about 0.5 s; if it has not by now, the link was dropped: send it again.
    const REOPEN_AFTER: Duration = Duration::from_millis(1500);
    /// Links sent again after the first, at most (it was unlimited: up to ~13 in a slow start).
    const MAX_RESENDS: u32 = 2;
    /// Results for the words are shown, yet no title matched by now: stop waiting (a second reading may still help).
    const GIVE_UP_WITH_RESULTS: Duration = Duration::from_millis(4500);
    /// Sound-alike titles are only considered after this, and only on a page that has stopped changing.
    const SOUND_AFTER: Duration = Duration::from_millis(3000);
    /// Spotify's main window fading in for the search, and out after the song starts.
    const FADE_IN_MS: u64 = 220;
    const FADE_OUT_MS: u64 = 300;
    /// How long Spotify may take to report playing after a press (it redraws its window meanwhile).
    const CONFIRM: Duration = Duration::from_millis(4000);
    /// Between looks at Spotify's window. Each look reads every button; looking more often overloaded Spotify until
    /// Windows reported it not responding (2026-12-10, during rapid back-to-back tests).
    const POLL: Duration = Duration::from_millis(700);

    pub enum Resume {
        Started,
        AlreadyPlaying,
    }

    /// What Windows' own media status says about Spotify (the one behind the volume flyout): playing or not, and the
    /// title. Unlike Spotify's buttons it does not vanish while Spotify redraws its window (seen live: a press was
    /// judged "not started" during such a redraw). Run on its own thread with a time limit, so a stuck query can never
    /// hold NEXUS. `None` when Windows has no Spotify session.
    pub fn media_status() -> Option<(bool, String)> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(media_status_now());
        });
        rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
    }

    fn media_status_now() -> Option<(bool, String)> {
        use windows::Media::Control::{
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        };
        let m = Manager::RequestAsync().ok()?.get().ok()?;
        let list = m.GetSessions().ok()?;
        for i in 0..list.Size().unwrap_or(0) {
            let Ok(s) = list.GetAt(i) else { continue };
            let id = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            if !id.to_lowercase().contains("spotify") {
                continue;
            }
            let playing = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok()? == Status::Playing;
            let title = s
                .TryGetMediaPropertiesAsync()
                .and_then(|op| op.get())
                .and_then(|p| p.Title())
                .map(|t| t.to_string())
                .unwrap_or_default();
            return Some((playing, title));
        }
        None
    }

    /// Ask Windows to resume Spotify. True when Windows accepted.
    fn media_play() -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
            let ok = (|| -> Option<bool> {
                let m = Manager::RequestAsync().ok()?.get().ok()?;
                let list = m.GetSessions().ok()?;
                for i in 0..list.Size().unwrap_or(0) {
                    let s = list.GetAt(i).ok()?;
                    if s.SourceAppUserModelId().map(|h| h.to_string().to_lowercase().contains("spotify")).unwrap_or(false) {
                        return s.TryPlayAsync().and_then(|op| op.get()).ok();
                    }
                }
                None
            })();
            let _ = tx.send(ok.unwrap_or(false));
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or(false)
    }

    /// After a press: did Spotify start (a new song, or from paused to playing) within `wait`? Windows' media status
    /// first; Spotify's own "Pause" button only when Windows has no Spotify session.
    fn started_since(a: &UIAutomation, before: &Option<(bool, String)>, pressed: &str, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        loop {
            match (before, media_status()) {
                (Some((was_playing, old_title)), Some((true, title)))
                    if !*was_playing || title != *old_title || super::play_match_score(&title, pressed) >= 90 =>
                {
                    return true
                }
                (None, Some((true, _))) => return true,
                (_, None) if buttons(a).iter().any(|(_, n)| n.trim() == "Pause") => return true,
                _ => {}
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn spotify_pids() -> Vec<u32> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, false, ProcessRefreshKind::new());
        sys.processes()
            .values()
            .filter(|p| p.name().to_string_lossy().eq_ignore_ascii_case("spotify.exe"))
            .map(|p| p.pid().as_u32())
            .collect()
    }

    /// Search links Spotify has not taken yet: each link starts a small `Spotify.exe --protocol-uri=...` that hands
    /// the search to the running Spotify and exits within about a second. One still alive after 3 s is stuck
    /// (2026-12-10: one per song piled up while Spotify was not answering, each showing a frozen "Spotify" window).
    pub(crate) fn stuck_links() -> usize {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::new().with_cmd(UpdateKind::Always));
        let spotify: Vec<&sysinfo::Process> =
            sys.processes().values().filter(|p| p.name().to_string_lossy().eq_ignore_ascii_case("spotify.exe")).collect();
        // When Spotify was not running, the link started Spotify itself, so the main player carries the same flag
        // (seen 2026-12-10: it was taken for a stuck link). The main player has renderer / GPU helpers; a link does not.
        let is_player = |pid: sysinfo::Pid| {
            spotify.iter().any(|c| {
                c.parent() == Some(pid)
                    && c.cmd().iter().any(|a| {
                        let a = a.to_string_lossy();
                        a.starts_with("--type=renderer") || a.starts_with("--type=gpu-process")
                    })
            })
        };
        spotify
            .iter()
            .filter(|p| p.cmd().iter().any(|a| a.to_string_lossy().starts_with("--protocol-uri")))
            .filter(|p| p.run_time() >= 3 && !is_player(p.pid()))
            .count()
    }

    /// Is Spotify able to take a search now? Not when its main window is not answering or a link is still stuck.
    pub(crate) fn can_take_a_search() -> Result<(), String> {
        if main_window().is_some_and(window_is_hung) {
            return Err("Spotify isn't responding right now, sir.".into());
        }
        if stuck_links() > 0 {
            return Err("Spotify hasn't taken my last search yet, sir, so I won't send another. It may need a restart.".into());
        }
        Ok(())
    }

    /// Every button in Spotify's windows, with its name.
    fn buttons(a: &UIAutomation) -> Vec<(UIElement, String)> {
        let pids = spotify_pids();
        if pids.is_empty() {
            return Vec::new();
        }
        let (Ok(root), Ok(any), Ok(is_button)) = (
            a.get_root_element(),
            a.create_true_condition(),
            a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Button as i32), None),
        ) else {
            return Vec::new();
        };
        // Fetch every button's name in the same call as the search: asking Spotify for 400 names one by one was most
        // of an 8-second wait (measured 2026-12-09).
        let Ok(cache) = a.create_cache_request() else { return Vec::new() };
        if cache.add_property(UIProperty::Name).is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for w in root.find_all(TreeScope::Children, &any).unwrap_or_default() {
            if !w.get_process_id().is_ok_and(|p| pids.contains(&p)) {
                continue;
            }
            for b in w.find_all_build_cache(TreeScope::Descendants, &is_button, &cache).unwrap_or_default() {
                let name = b.get_cached_name().unwrap_or_default();
                out.push((b, name));
            }
        }
        out
    }

    /// UI Automation on this thread. `new()` sets COM to the multithreaded mode and fails with "Cannot change thread
    /// mode after it is set" on a pooled thread that already joined COM in the single-threaded mode (seen live
    /// 2026-12-09); UI Automation works in either mode, so then use COM as it already is.
    fn automation() -> Result<UIAutomation, String> {
        UIAutomation::new().or_else(|_| UIAutomation::new_direct()).map_err(|e| e.to_string())
    }

    /// The window the user is working in right now (0 if none).
    pub fn foreground() -> isize {
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 }
    }

    fn pid_of(hwnd: isize) -> u32 {
        let mut pid = 0u32;
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::Foundation::HWND(hwnd), &mut pid);
        }
        pid
    }

    /// Put a window on top of the others without activating it. A plain `HWND_TOP` from NEXUS is refused while
    /// another app is in front (measured 2026-12-10: Spotify stayed below the user's window and its fade-in ran
    /// unseen); a brief always-on-top, then back to normal, is allowed and leaves it on top of the normal windows.
    pub(crate) fn raise_without_focus(hwnd: isize) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(HWND(hwnd), HWND(-1), 0, 0, 0, 0, flags); // HWND_TOPMOST
            let _ = SetWindowPos(HWND(hwnd), HWND(-2), 0, 0, 0, 0, flags); // HWND_NOTOPMOST
        }
    }

    /// Send a window behind every other window, without activating it.
    pub(crate) fn send_to_bottom(hwnd: isize) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        unsafe {
            let _ = SetWindowPos(HWND(hwnd), HWND(1), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // HWND_BOTTOM
        }
    }

    /// Is window `a` above window `b` in the z-order (both top-level)?
    pub(crate) fn is_above(a: isize, b: isize) -> bool {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_HWNDPREV};
        let mut h = b;
        for _ in 0..2000 {
            h = unsafe { GetWindow(HWND(h), GW_HWNDPREV).0 };
            if h == 0 {
                return false;
            }
            if h == a {
                return true;
            }
        }
        false
    }

    /// Spotify's main window (the large titled one), if it is open and not minimised.
    pub(crate) fn main_window() -> Option<isize> {
        main_window_of(&spotify_pids())
    }

    /// [`main_window`] for already known Spotify processes (no process list read).
    pub(crate) fn main_window_of(pids: &[u32]) -> Option<isize> {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
        if pids.is_empty() {
            return None;
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            let out = &mut *(l.0 as *mut Vec<(isize, u32)>);
            let mut c = [0u16; 32];
            let n = GetClassNameW(h, &mut c);
            if &c[..n.max(0) as usize] == "Chrome_WidgetWin_1".encode_utf16().collect::<Vec<_>>().as_slice()
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && GetWindowTextLengthW(h) > 0
            {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, &mut pid);
                out.push((h.0, pid));
            }
            BOOL(1)
        }
        let mut v: Vec<(isize, u32)> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
        }
        v.into_iter().find(|(h, pid)| pids.contains(pid) && window_is_main(*h)).map(|(h, _)| h)
    }

    /// Keeps the keyboard in the user's app for the whole "play X" (owner 2026-12-10: focus went back and forth
    /// "like an order flow"). Measured that day with `live_transition_timeline`: Spotify takes the focus when the
    /// search link lands, its mini player takes it, the Windows shell takes it twice around the track change, and
    /// about 0.6 s after NEXUS said "Done" Spotify took it again and stayed in front. NEXUS cannot stop those, so one
    /// watcher gives the focus straight back each time, until 3 s after the hand-off.
    ///
    /// * While searching (`Phase::Show`) Spotify is kept visible on top, without the focus ("show, then shrink").
    /// * After the song started (`Phase::Shrink`) Spotify's main window is kept behind the user's window.
    /// * It stops at the user's first key press or click (they may be choosing Spotify themselves), and it only
    ///   runs when the user was in another app.
    pub(crate) struct FocusKeeper {
        state: std::sync::Arc<KeeperState>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    struct KeeperState {
        user: isize,
        start: Instant,
        /// 0 = show, 1 = hand-off (the fade-out runs; focus only), 2 = shrink, 3 = stop
        phase: std::sync::atomic::AtomicU8,
        /// When the shrink phase began (ms since the keeper started); the keeper ends 3 s later.
        shrink_at: std::sync::atomic::AtomicU64,
    }

    /// How long the keeper keeps guarding after the hand-off (the late grab came 0.6 s after "Done").
    const KEEP_AFTER_HANDOFF_MS: u64 = 3000;
    /// Never longer than this in total (a slow start can take 20 s).
    const KEEP_AT_MOST_MS: u64 = 40_000;

    /// What the keeper does when it looks. Pure, so the rules are tested without windows.
    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum KeeperStep {
        Nothing,
        /// Focus back to the user's window, then Spotify's main window back on top without the focus.
        RefocusAndShow,
        /// Focus back to the user's window only.
        Refocus,
        /// Focus back to the user's window, Spotify's main window behind.
        RefocusAndHide,
        /// The user has the focus but Spotify's main window popped above it.
        Hide,
        Stop,
    }

    /// `phase`: 0 show, 1 hand-off, 2 shrink, 3 stop. `spotify_has_focus`: the foreground window belongs to
    /// Spotify (main or mini) or to the shell's activation windows. `main_above_user`: Spotify's main window is above
    /// the user's. During the hand-off only the focus is returned: `to_background` is fading the window out and
    /// moving it behind, and moving it here as well would cut the fade short.
    pub(crate) fn keeper_step(
        phase: u8,
        user_gone: bool,
        user_input: bool,
        spotify_has_focus: bool,
        main_above_user: bool,
        elapsed_ms: u64,
        shrink_at_ms: u64,
    ) -> KeeperStep {
        if phase >= 3 || user_gone || user_input || elapsed_ms > KEEP_AT_MOST_MS {
            return KeeperStep::Stop;
        }
        if phase == 2 && elapsed_ms > shrink_at_ms.saturating_add(KEEP_AFTER_HANDOFF_MS) {
            return KeeperStep::Stop;
        }
        match (phase, spotify_has_focus, main_above_user) {
            (0, true, _) => KeeperStep::RefocusAndShow,
            (1, true, _) => KeeperStep::Refocus,
            (2, true, _) => KeeperStep::RefocusAndHide,
            (2, false, true) => KeeperStep::Hide,
            _ => KeeperStep::Nothing,
        }
    }

    impl FocusKeeper {
        /// Start guarding the user's window `user` (the window in front when the command came). Returns `None` when
        /// the user was in Spotify itself or nothing was in front.
        pub(crate) fn start(user: isize) -> Option<FocusKeeper> {
            // Tests compare with and without the keeper (NEXUS_NO_KEEPER=1); the app always has it.
            if cfg!(test) && std::env::var("NEXUS_NO_KEEPER").is_ok_and(|v| v == "1") {
                return None;
            }
            let pids = spotify_pids();
            if user == 0 || pids.contains(&pid_of(user)) {
                return None;
            }
            let state = std::sync::Arc::new(KeeperState {
                user,
                start: Instant::now(),
                phase: std::sync::atomic::AtomicU8::new(0),
                shrink_at: std::sync::atomic::AtomicU64::new(u64::MAX / 2),
            });
            let s = state.clone();
            let thread = std::thread::Builder::new()
                .name("spotify-focus-keeper".into())
                .spawn(move || keep(s, pids))
                .ok()?;
            Some(FocusKeeper { state, thread: Some(thread) })
        }

        /// The song is playing and `to_background` is about to fade Spotify out: return the focus only.
        pub(crate) fn hand_off(&self) {
            self.state.phase.store(1, std::sync::atomic::Ordering::SeqCst);
        }

        /// `to_background` is done: keep Spotify behind and the focus with the user for 3 more seconds.
        pub(crate) fn shrink(&self) {
            let now = self.state.start.elapsed().as_millis() as u64;
            self.state.shrink_at.store(now, std::sync::atomic::Ordering::SeqCst);
            self.state.phase.store(2, std::sync::atomic::Ordering::SeqCst);
        }

        /// Let it finish its guard time on its own thread (the reply is not held up).
        pub(crate) fn release(mut self) {
            if let Some(t) = self.thread.take() {
                drop(t); // detached: it ends by itself within KEEP_AFTER_HANDOFF_MS
            }
        }

        /// Stop now (the play failed or was cancelled): the user keeps whatever is in front.
        pub(crate) fn stop(mut self) {
            self.state.phase.store(3, std::sync::atomic::Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// The keeper gives the focus back at most this many times per play, then stops: a tug-of-war with Spotify
    /// over many songs in a row was the likely cause of Spotify freezing on 2026-12-10 (stuck search links,
    /// "not responding" windows).
    const MAX_HANDBACKS: u32 = 3;
    /// Between looks. 15 ms (the first version) read the process list and every window ~60 times a second.
    const KEEPER_TICK: Duration = Duration::from_millis(50);

    /// Is this window's thread answering messages? (Windows' own "not responding" test.)
    pub(crate) fn window_is_hung(hwnd: isize) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow(windows::Win32::Foundation::HWND(hwnd)).as_bool() }
    }

    fn keep(s: std::sync::Arc<KeeperState>, mut pids: Vec<u32>) {
        use std::sync::atomic::Ordering;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, IsWindow};
        let start = s.start;
        let cursor_at_start = cursor();
        let mut refocused = 0u32;
        let mut shown = false;
        let mut last_pids = Instant::now();
        let mut main = main_window_of(&pids);
        let mut last_main = Instant::now();
        let mut why = "its time ran out";
        loop {
            let elapsed = start.elapsed().as_millis() as u64;
            if last_pids.elapsed() > Duration::from_secs(2) {
                pids = spotify_pids(); // Spotify may have been started by the search link
                last_pids = Instant::now();
            }
            if last_main.elapsed() > Duration::from_millis(500) {
                main = main_window_of(&pids);
                last_main = Instant::now();
            }
            // Never touch a Spotify that is not answering: every move would wait on it and add to its load.
            if main.is_some_and(window_is_hung) {
                why = "Spotify stopped answering";
                break;
            }
            if refocused >= MAX_HANDBACKS {
                why = "it handed the focus back the most times allowed";
                break;
            }
            let fg = foreground();
            let shell_activation = {
                let mut c = [0u16; 64];
                let n = unsafe { GetClassNameW(HWND(fg), &mut c) };
                let class = String::from_utf16_lossy(&c[..n.max(0) as usize]);
                // the shell windows seen taking the focus around a track change
                class == "ForegroundStaging" || class == "XamlExplorerHostIslandWindow"
            };
            let spotify_has_focus = fg != 0 && fg != s.user && (pids.contains(&pid_of(fg)) || shell_activation);
            let main_above_user = main.is_some_and(|m| is_above(m, s.user));
            let user_input = user_is_acting(cursor_at_start);
            let step = keeper_step(
                s.phase.load(Ordering::SeqCst),
                !unsafe { IsWindow(HWND(s.user)).as_bool() },
                user_input,
                spotify_has_focus,
                main_above_user,
                elapsed,
                s.shrink_at.load(Ordering::SeqCst),
            );
            match step {
                KeeperStep::Stop => {
                    if user_input {
                        why = "the user moved the mouse or held a key";
                    }
                    break;
                }
                KeeperStep::Nothing => {}
                KeeperStep::RefocusAndShow => {
                    crate::app_registry::focus_window(s.user);
                    // Spotify is put back in view once; raising it again and again invited it to grab again.
                    if let (Some(m), false) = (main, shown) {
                        raise_without_focus(m);
                        shown = true;
                    }
                    refocused += 1;
                }
                KeeperStep::Refocus => {
                    crate::app_registry::focus_window(s.user);
                    refocused += 1;
                }
                KeeperStep::RefocusAndHide => {
                    if let Some(m) = main.filter(|_| main_above_user) {
                        send_to_bottom(m);
                    }
                    crate::app_registry::focus_window(s.user);
                    refocused += 1;
                }
                KeeperStep::Hide => {
                    if let Some(m) = main {
                        send_to_bottom(m);
                    }
                }
            }
            std::thread::sleep(KEEPER_TICK);
        }
        tracing::info!(
            "spotify_ui: focus keeper ended after {} ms ({why}); focus handed back {refocused} time(s)",
            start.elapsed().as_millis()
        );
        #[cfg(test)]
        println!("  keeper ended after {} ms ({why}); focus handed back {refocused} time(s)", start.elapsed().as_millis());
    }

    fn cursor() -> (i32, i32) {
        let mut p = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    /// Has the user started doing something themselves? Not Windows' "last input" time: Spotify (like Chromium apps)
    /// takes the focus by simulating a key press, which moves that time too (measured 2026-12-10: the keeper stopped
    /// at Spotify's first grab). Real signs only: the mouse moved, a mouse button is down, or Alt or Win is held
    /// (switching windows by keyboard).
    fn user_is_acting(cursor_at_start: (i32, i32)) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let (x0, y0) = cursor_at_start;
        let (x, y) = cursor();
        let moved = (x - x0).abs() > 8 || (y - y0).abs() > 8;
        // VK_LBUTTON, VK_RBUTTON, VK_MENU (Alt), VK_LWIN, VK_RWIN
        let held = [0x01, 0x02, 0x12, 0x5B, 0x5C].iter().any(|vk| unsafe { GetAsyncKeyState(*vk) } as u16 & 0x8000 != 0);
        moved || held
    }

    /// Spotify comes forward for the search so the owner sees it work (owner's choice 2026-12-10: "show, then shrink"):
    /// a minimised or tray-hidden main window is restored with Windows' own animation, a covered one is raised; all
    /// without activation, so the keyboard stays in the user's app. A minimised Spotify also ignored the first search
    /// link, and a tray-hidden one cannot be read, so this is needed either way. Returns true when the window had to be
    /// restored (slow start). Only Spotify's own titled top-level windows are touched.
    pub fn bring_forward_for_search() -> bool {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            ShowWindow, SW_SHOWNOACTIVATE,
        };
        let pids = spotify_pids();
        if pids.is_empty() {
            return true; // not running: the search link starts it, which is slow
        }
        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let out = &mut *(lparam.0 as *mut Vec<(isize, u32, bool, bool, String)>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut class);
            let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
            out.push((hwnd.0, pid, IsWindowVisible(hwnd).as_bool(), IsIconic(hwnd).as_bool(), class));
            let _ = GetWindowTextLengthW(hwnd);
            BOOL(1)
        }
        let mut all: Vec<(isize, u32, bool, bool, String)> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        }
        // Spotify's own window when it is hidden or minimised: its class, its process, and a title.
        let candidates: Vec<isize> = all
            .iter()
            .filter(|(h, pid, visible, iconic, class)| {
                pids.contains(pid)
                    && class == "Chrome_WidgetWin_1"
                    && (!*visible || *iconic)
                    && unsafe { GetWindowTextLengthW(HWND(*h)) } > 0
            })
            .map(|(h, ..)| *h)
            .collect();
        // A visible main window is raised to the top (no activation, no animation needed).
        let visible_main: Vec<isize> = all
            .iter()
            .filter(|(h, pid, visible, iconic, class)| {
                pids.contains(pid) && *visible && !*iconic && class == "Chrome_WidgetWin_1" && window_is_main(*h)
            })
            .map(|(h, ..)| *h)
            .collect();
        if let Some(h) = visible_main.first() {
            let in_front = pids.contains(&pid_of(foreground()));
            if !in_front {
                // Fade in on top instead of popping up in one frame (owner: "smoothness is not there").
                if is_above(*h, foreground()) {
                    return false; // already on top of the user's window
                }
                let f = super::fade::begin(*h, 0);
                raise_without_focus(*h);
                super::fade::run(&f, 0, 255, FADE_IN_MS);
                super::fade::end(f);
            }
            return false;
        }
        let mut restored = false;
        for h in candidates.iter().filter(|h| window_is_main(**h)).take(1) {
            restored = true;
            unsafe {
                // Restored while transparent, put on top, then faded in, all without taking the keyboard.
                let f = super::fade::begin(*h, 0);
                let _ = ShowWindow(HWND(*h), SW_SHOWNOACTIVATE);
                raise_without_focus(*h);
                super::fade::run(&f, 0, 255, FADE_IN_MS);
                super::fade::end(f);
            }
            tracing::info!("spotify_ui: Spotify's main window was hidden or minimised; brought forward for the search");
        }
        restored
    }

    /// Is this Spotify's main window (the one with the "Open/Close Miniplayer" toggle) rather than the mini player?
    /// Judged by size: the mini player is small, the main window is not.
    fn window_is_main(hwnd: isize) -> bool {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let mut r = RECT::default();
        unsafe {
            if !GetWindowRect(HWND(hwnd), &mut r).as_bool() {
                return false;
            }
        }
        // A minimised window reports a tiny rectangle off-screen; accept it (it is restored to its real size).
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        r.left <= -30000 || (w >= 800 && h >= 500)
    }

    /// Music is playing: keep it out of the way. Always open Spotify's mini player (its own small always-on-top window)
    /// if it is not open. When the user was working in another window, also give the focus back to it and send the main
    /// Spotify window behind the other windows without activating it; when they were in Spotify itself, leave Spotify as it is. Best
    /// effort: never fails the play.
    pub fn to_background(prev: isize) {
        let pids = spotify_pids();
        if pids.is_empty() {
            return;
        }
        let elsewhere = prev != 0 && !pids.contains(&pid_of(prev));
        let Ok(a) = automation() else { return };
        let (Ok(root), Ok(any), Ok(is_button), Ok(cache)) = (
            a.get_root_element(),
            a.create_true_condition(),
            a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Button as i32), None),
            a.create_cache_request(),
        ) else {
            return;
        };
        let _ = cache.add_property(UIProperty::Name);
        // Focus goes back to the user ONCE, at the very end (owner 2026-12-10: focus bounced user → Spotify → user →
        // Spotify → user "like an order flow"). Spotify is sent behind, not minimised, so nothing hands focus around.
        // The main window is the one with the mini player toggle ("Open Miniplayer" / "Close Miniplayer"). Spotify
        // redraws its window right after a song starts (seen live: 0, 4, 184, 340 buttons), so one look can miss the
        // toggle: keep looking for a few seconds, and say when it was never found.
        let until = Instant::now() + Duration::from_secs(4);
        let mut done = false;
        'search: while !done && Instant::now() < until {
        for w in root.find_all(TreeScope::Children, &any).unwrap_or_default() {
            if !w.get_process_id().is_ok_and(|p| pids.contains(&p)) {
                continue;
            }
            let buttons = w.find_all_build_cache(TreeScope::Descendants, &is_button, &cache).unwrap_or_default();
            let named = |n: &str| buttons.iter().find(|b| b.get_cached_name().is_ok_and(|x| x.trim() == n));
            if named("Open Miniplayer").is_some() || named("Close Miniplayer").is_some() {
                note_library_names(&a, &w);
            }
            let mini = if let Some(open) = named("Open Miniplayer") {
                match press(open) {
                    Ok(()) => {
                        std::thread::sleep(Duration::from_millis(300));
                        "opened"
                    }
                    Err(e) => {
                        tracing::info!("spotify_ui: could not open the mini player: {e}");
                        "could not be opened"
                    }
                }
            } else if named("Close Miniplayer").is_some() {
                "already open"
            } else {
                continue; // not the main window
            };
            if elsewhere {
                if let Ok(h) = w.get_native_window_handle() {
                    let hwnd: isize = h.into();
                    // Fade out with the mini player already showing, then go behind every window while invisible and
                    // only then become opaque again. Behind rather than minimised: a minimised Spotify spends the next
                    // search link on restoring itself (seen live again: every song needed a second link, ~2.5 s).
                    // Already behind the user's window (the shell often reorders windows around a track
                    // change): a fade there is unseen and only costs time.
                    if is_above(hwnd, prev) {
                        let f = super::fade::begin(hwnd, 255);
                        super::fade::run(&f, 255, 0, FADE_OUT_MS);
                        send_to_bottom(hwnd);
                        super::fade::end(f);
                    } else {
                        send_to_bottom(hwnd);
                    }
                }
            }
            tracing::info!(
                "spotify_ui: mini player {mini}; main window {}",
                if elsewhere { "faded out behind, focus back to the user's window" } else { "left as it was (user was in Spotify)" }
            );
            #[cfg(test)]
            println!("mini player {mini}; elsewhere={elsewhere}");
            done = true;
            continue 'search;
        }
        std::thread::sleep(Duration::from_millis(300));
        }
        if !done {
            tracing::info!("spotify_ui: mini player toggle not found in Spotify's windows within 4 s");
            #[cfg(test)]
            println!("mini player toggle not found");
        }
        // A newly opened mini player may take the focus too: hand it back once more.
        if elsewhere && foreground() != prev {
            crate::app_registry::focus_window(prev);
        }
    }

    /// The artists and playlists in Spotify's "Your Library" list go into the owner's word list (once a day is enough;
    /// unknown names are added, known ones kept).
    static LIBRARY_READ: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    /// The Spotify processes last warmed up (a restart gives new ones).
    static WARMED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

    /// One light request to a Spotify NEXUS has not asked before (after a restart): Chromium builds its accessibility
    /// tree only once a program asks, and that takes 10-15 s, so start it when the user says "Nexus", not when the
    /// search begins. One FindFirst per window; nothing is pressed.
    fn warm_up() {
        let mut pids = spotify_pids();
        pids.sort_unstable();
        if pids.is_empty() {
            return;
        }
        {
            let mut w = WARMED.lock().unwrap_or_else(|e| e.into_inner());
            if *w == pids {
                return;
            }
            *w = pids.clone();
        }
        let Ok(a) = automation() else { return };
        let (Ok(root), Ok(any), Ok(is_button)) = (
            a.get_root_element(),
            a.create_true_condition(),
            a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Button as i32), None),
        ) else {
            return;
        };
        for w in root.find_all(TreeScope::Children, &any).unwrap_or_default() {
            if w.get_process_id().is_ok_and(|p| pids.contains(&p)) {
                let _ = w.find_first(TreeScope::Descendants, &is_button);
            }
        }
        tracing::info!("spotify_ui: warmed up a newly started Spotify");
    }

    fn library_fresh() -> bool {
        LIBRARY_READ.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < Duration::from_secs(24 * 3600))
    }

    /// Read Spotify's "Your Library" into the word list now, if not done today and Spotify is open. Called on every
    /// wake ("Nexus" or the hotkey) in the background, so the list is ready before the command is transcribed.
    pub fn learn_library() {
        warm_up();
        if library_fresh() {
            return;
        }
        let pids = spotify_pids();
        if pids.is_empty() {
            return;
        }
        let Ok(a) = automation() else { return };
        let (Ok(root), Ok(any)) = (a.get_root_element(), a.create_true_condition()) else { return };
        for w in root.find_all(TreeScope::Children, &any).unwrap_or_default() {
            if w.get_process_id().is_ok_and(|p| pids.contains(&p)) {
                note_library_names(&a, &w);
                if library_fresh() {
                    return;
                }
            }
        }
    }

    fn note_library_names(a: &UIAutomation, main: &UIElement) {
        if library_fresh() {
            return;
        }
        let (Ok(is_grid), Ok(is_button)) = (
            a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::DataGrid as i32), None),
            a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Button as i32), None),
        ) else {
            return;
        };
        let Some(grid) = main
            .find_all(TreeScope::Descendants, &is_grid)
            .unwrap_or_default()
            .into_iter()
            .find(|g| g.get_name().is_ok_and(|n| n == "Your Library"))
        else {
            return;
        };
        let names: Vec<String> = grid
            .find_all(TreeScope::Descendants, &is_button)
            .unwrap_or_default()
            .iter()
            .filter_map(|b| b.get_name().ok())
            .filter_map(|n| super::play_button_title(&n).map(str::to_string))
            .collect();
        if names.is_empty() {
            return;
        }
        tracing::info!("spotify_ui: {} names from Your Library offered to the word list", names.len());
        crate::vocabulary::note_library(&names);
        *LIBRARY_READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }

    /// Spotify's current page, as its Document element names it ("Search for kesariya | Spotify"). Test helper for the
    /// by-hand live recorder; the live path asks for every page (`current_pages_with`).
    #[cfg(test)]
    pub fn current_page() -> Option<String> {
        current_page_with(&automation().ok()?)
    }

    /// [`current_page`] on an existing UI Automation connection: a new connection per look made Spotify rebuild its
    /// accessibility tree (seen live: the first look took 15 s, later ones found nothing).
    #[cfg(test)]
    fn current_page_with(a: &UIAutomation) -> Option<String> {
        current_pages_with(a).into_iter().next()
    }

    /// Every page name in Spotify's windows. More than one can show: the mini player keeps the name of an older
    /// search (seen live), so a check must accept the search if ANY of them is it.
    fn current_pages_with(a: &UIAutomation) -> Vec<String> {
        let mut out = Vec::new();
        let _ = (|| -> Option<()> {
        let pids = spotify_pids();
        let root = a.get_root_element().ok()?;
        let any = a.create_true_condition().ok()?;
        // While a song plays, Spotify names its Document after the song and the page name moves to the "main" Group
        // (seen live: Document "Apna Bana Le • Sachin-Jigar…", Group "Search for apna+bana+le | Spotify"): look at both.
        let is_doc = a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Document as i32), None).ok()?;
        let is_group = a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Group as i32), None).ok()?;
        let either = a.create_or_condition(is_doc, is_group).ok()?;
        let cache = a.create_cache_request().ok()?;
        cache.add_property(UIProperty::Name).ok()?;
        for w in root.find_all(TreeScope::Children, &any).unwrap_or_default() {
            if !w.get_process_id().is_ok_and(|p| pids.contains(&p)) {
                continue;
            }
            for d in w.find_all_build_cache(TreeScope::Descendants, &either, &cache).unwrap_or_default() {
                if let Ok(n) = d.get_cached_name() {
                    if n.ends_with("| Spotify") && !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
        Some(())
        })();
        out
    }

    /// Live, by hand: does a link sent with ShellExecuteW reach Spotify from a thread in each COM mode?
    #[test]
    #[ignore = "sends search links to the real Spotify; run by hand"]
    fn live_link_by_com_mode() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
        for (label, mode, q) in [("none", None, "arijit singh"), ("MTA", Some(COINIT_MULTITHREADED), "kesariya"),
            ("STA", Some(COINIT_APARTMENTTHREADED), "tum hi ho"), ("MTA", Some(COINIT_MULTITHREADED), "raataan lambiyan")] {
            let q = q.to_string();
            let page = std::thread::spawn(move || {
                if let Some(m) = mode {
                    let _ = unsafe { CoInitializeEx(std::ptr::null(), m) };
                }
                let ok = crate::app_registry::launch_shell_execute(&super::spotify_search_uri(&q));
                std::thread::sleep(Duration::from_millis(2500));
                (ok.is_ok(), current_page())
            })
            .join()
            .unwrap();
            println!("COM {label:5} link ok={} page now {:?}", page.0, page.1);
        }
    }

    /// The live failure: a pooled thread already in COM's single-threaded mode.
    #[test]
    fn automation_starts_on_a_thread_already_in_single_threaded_com() {
        std::thread::spawn(|| {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
            unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED).expect("STA") };
            assert!(UIAutomation::new().is_err(), "the plain constructor fails here (the live bug)");
            assert!(automation().is_ok(), "the helper uses COM as it is");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_focus_keeper_follows_its_phases() {
        use KeeperStep::*;
        let step = |phase, input, spotify, above, t, shrink| keeper_step(phase, false, input, spotify, above, t, shrink);
        // searching: a grab is answered by focus back, Spotify kept in view
        assert_eq!(step(0, false, true, true, 100, u64::MAX / 2), RefocusAndShow);
        assert_eq!(step(0, false, false, true, 100, u64::MAX / 2), Nothing, "Spotify on top without the focus is the point");
        // hand-off: focus only, never a move (the fade-out is running)
        assert_eq!(step(1, false, true, true, 100, u64::MAX / 2), Refocus);
        assert_eq!(step(1, false, false, true, 100, u64::MAX / 2), Nothing);
        // after the hand-off: a late grab or a pop-up is undone, for 3 s
        assert_eq!(step(2, false, true, false, 5000, 4000), RefocusAndHide);
        assert_eq!(step(2, false, false, true, 5000, 4000), Hide);
        assert_eq!(step(2, false, false, false, 5000, 4000), Nothing);
        assert_eq!(step(2, false, true, true, 4000 + KEEP_AFTER_HANDOFF_MS + 1, 4000), Stop);
        // the user acting always wins, in every phase
        for phase in 0..3 {
            assert_eq!(step(phase, true, true, true, 100, 50), Stop);
        }
        assert_eq!(keeper_step(0, true, false, true, true, 100, 0), Stop, "the user's window closed");
        assert_eq!(step(0, false, true, true, KEEP_AT_MOST_MS + 1, u64::MAX / 2), Stop, "never longer than the cap");
        assert_eq!(step(3, false, true, true, 100, 0), Stop);
    }

    #[cfg(test)]
    pub fn pids_for_test() -> Vec<u32> {
        spotify_pids()
    }
    #[cfg(test)]
    pub fn buttons_for_test(a: &UIAutomation) -> Vec<(UIElement, String)> {
        buttons(a)
    }

    /// Press a button. Most of Spotify's are plain buttons (Invoke); "Open Miniplayer" is a toggle (seen live
    /// 2026-12-09: Invoke failed on it, so the mini player never opened).
    fn press(b: &UIElement) -> Result<(), String> {
        b.get_pattern::<UIInvokePattern>()
            .and_then(|p| p.invoke())
            .or_else(|_| b.get_pattern::<UITogglePattern>().and_then(|p| p.toggle()))
            .map_err(|e| e.to_string())
    }

    /// After the search was opened: press the play button whose title best matches. Returns the title pressed.
    /// `slow_start`: Spotify was closed, hidden or minimised a moment ago, so it needs longer and may ignore the first
    /// link (seen live: still on its home page after 12 s).
    pub fn press_matching_play(
        query: &str,
        generation: u64,
        slow_start: bool,
        reopen: impl Fn() -> Result<(), String>,
    ) -> Result<String, String> {
        let a = automation()?;
        let started = Instant::now();
        let before = media_status();
        std::thread::sleep(SETTLE);
        let mut deadline = Instant::now() + if slow_start { WAIT_SLOW } else { WAIT };
        let mut scans = 0;
        let mut last_link = Instant::now();
        let mut last_sound: Option<String> = None;
        let mut has_words = false;
        let mut press_failures = 0u32;
        let mut resends = 0u32;
        loop {
            if crate::orchestrator::cancelled_since(generation) {
                return Err("cancelled".into());
            }
            if main_window().is_some_and(window_is_hung) {
                return Err("Spotify stopped responding".into());
            }
            // Until the results show the words asked for, Spotify has not taken the search: send it again.
            // At most MAX_RESENDS more links, and none while an earlier one is still stuck (each link is a process).
            if !has_words && last_link.elapsed() >= REOPEN_AFTER && resends < MAX_RESENDS {
                last_link = Instant::now();
                if stuck_links() > 0 {
                    tracing::info!("spotify_ui: an earlier search link is still stuck; not sending another");
                } else {
                    resends += 1;
                    tracing::info!("spotify_ui: no results for '{query}' after {} ms; sending the search again", started.elapsed().as_millis());
                    let _ = reopen();
                }
            }
            let list = buttons(&a);
            scans += 1;
            tracing::debug!("spotify_ui: scan {scans}: {} buttons at {} ms", list.len(), started.elapsed().as_millis());
            let names: Vec<String> = list.iter().map(|(_, n)| n.clone()).collect();
            // A freshly (re)started Spotify shows Windows only a handful of its buttons until it has built its
            // accessibility tree, which takes 10-15 s after the first request (live 2026-12-10: 4 buttons, NEXUS gave
            // up at 8 s). While it is still that bare, allow the slow-start time.
            if names.len() < LOADING_BUTTONS && deadline < started + WAIT_SLOW {
                tracing::info!("spotify_ui: Spotify still shows only {} buttons; waiting for it to load", names.len());
                deadline = started + WAIT_SLOW;
            }
            // Once the search is confirmed, the page is not read again (one full read less per look).
            let pages = if has_words { Vec::new() } else { current_pages_with(&a) };
            #[cfg(test)]
            println!("      scan {scans} at {} ms: pages {pages:?}, {} buttons", started.elapsed().as_millis(), list.len());
            has_words = has_words || pages.iter().any(|p| super::page_is_search_for(p, query));
            // The words; or the title that SOUNDS like them, only after SOUND_AFTER and only when two scans in a row
            // agree on it. Seen live: at 1.5 s a half-loaded page had "Kamariya" but not yet "Kesariya", and an early
            // sound match played the wrong song.
            let sound = (started.elapsed() >= SOUND_AFTER).then(|| super::sound_alike_play_button(&names, query)).flatten();
            let sound_name = sound.map(|i| names[i].clone());
            let agreed = sound.filter(|_| sound_name.is_some() && sound_name == last_sound);
            last_sound = sound_name;
            // A title that only STARTS with the words ("Tum Hi Ho Bandhu" for "tum hi ho") waits for the page to
            // settle: the same title often appears a moment later (measured 2026-12-10).
            let scored = super::best_play_button_scored(&names, query);
            let early_prefix = scored.is_some_and(|(_, s)| s < 86) && started.elapsed() < SOUND_AFTER;
            let pick = if early_prefix { None } else { scored.map(|(i, _)| i).or(agreed) };
            if let Some(i) = pick {
                let found = started.elapsed().as_millis();
                let title = super::play_button_title(&names[i]).unwrap_or(query).to_string();
                if crate::orchestrator::cancelled_since(generation) {
                    return Err("cancelled".into());
                }
                // Spotify redraws its results right after a search, so the button found a moment ago may be gone
                // (live: the press failed with "The operation completed successfully"). Look again and press the new one.
                if let Err(e) = press(&list[i].0) {
                    press_failures += 1;
                    tracing::info!("spotify_ui: pressing '{}' failed ({e}); looking again", names[i]);
                    if press_failures >= 3 {
                        return Err(format!("pressing '{}' failed three times: {e}", names[i]));
                    }
                    std::thread::sleep(POLL);
                    continue;
                }
                if !started_since(&a, &before, &title, CONFIRM) {
                    return Err(format!(
                        "pressed '{}' but Spotify did not start playing (Windows reports {:?}, before {:?})",
                        names[i],
                        media_status(),
                        before
                    ));
                }
                tracing::info!(
                    "spotify_ui: '{}' found after {found} ms ({scans} scans), pressed by {} ms",
                    names[i],
                    started.elapsed().as_millis()
                );
                // What Windows says started, when it says: a card can start something else (a playlist's first song).
                if let Some((true, now)) = media_status() {
                    if super::play_match_score(&now, &title) < 70 && super::play_match_score(&title, &now) < 70 {
                        tracing::info!("spotify_ui: pressed '{}' but Windows reports '{now}' playing", names[i]);
                    }
                    return Ok(now);
                }
                #[cfg(test)]
                println!("found after {found} ms ({scans} scans), pressed by {} ms", started.elapsed().as_millis());
                return Ok(title);
            }
            // Results for these words are on screen and nothing matched for a while: the words are wrong, not slow.
            // Even after waking Spotify: once results for these very words are on screen, the search has loaded
            // (seen live: "case area" results shown, yet NEXUS waited the full 20 s and the owner cancelled).
            let gave_up = has_words && started.elapsed() >= GIVE_UP_WITH_RESULTS;
            if Instant::now() >= deadline || gave_up {
                return Err(format!(
                    "no play button matched among {} buttons ({})",
                    names.len(),
                    if has_words { "results were shown" } else { "Spotify never showed results for it" }
                ));
            }
            std::thread::sleep(POLL);
        }
    }

    /// Resume Spotify, or report that it already plays. Windows' media status first (it is the player's own state,
    /// not a guess from buttons); the player bar's Play button when Windows has no Spotify session yet (Spotify just
    /// started).
    pub fn resume(generation: u64) -> Result<Resume, String> {
        if spotify_pids().is_empty() {
            super::open_address("spotify:")?;
        }
        let a = automation()?;
        let before = media_status();
        match &before {
            Some((true, _)) => return Ok(Resume::AlreadyPlaying),
            Some((false, title)) => {
                if crate::orchestrator::cancelled_since(generation) {
                    return Err("cancelled".into());
                }
                if media_play() && started_since(&a, &before, title, CONFIRM) {
                    return Ok(Resume::Started);
                }
                tracing::info!("spotify_ui: Windows could not resume Spotify; trying its Play button");
            }
            None => {}
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let list = buttons(&a);
            if before.is_none() && list.iter().any(|(_, n)| n.trim() == "Pause") {
                return Ok(Resume::AlreadyPlaying);
            }
            if crate::orchestrator::cancelled_since(generation) {
                return Err("cancelled".into());
            }
            if let Some((b, _)) = list.iter().find(|(_, n)| n.trim() == "Play") {
                press(b)?;
                return if started_since(&a, &before, "", CONFIRM) {
                    Ok(Resume::Started)
                } else {
                    Err("pressed Play but Spotify did not start".into())
                };
            }
            if Instant::now() >= deadline {
                return Err(format!("no Play button among {} buttons", list.len()));
            }
            std::thread::sleep(POLL);
        }
    }
}

/// Smooth fades for Spotify's main window (owner 2026-12-10: "working is the best but smoothness is not there"):
/// raising or hiding a window is a one-frame jump that Windows does not animate, so NEXUS fades it itself through the
/// window's alpha. The window is made layered only for the fade and put back exactly as it was afterwards (a layered
/// window that is left at full opacity costs nothing, but the original style is restored anyway).
#[cfg(target_os = "windows")]
pub(crate) mod fade {
    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn SetLayeredWindowAttributes(hwnd: isize, color_key: u32, alpha: u8, flags: u32) -> i32;
    }
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: isize = 0x0008_0000;
    const LWA_ALPHA: u32 = 0x2;
    /// One frame at about 60 per second.
    const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

    /// Alpha for `step` of `steps`, eased (slow at both ends), from `from` to `to`. Pure.
    pub(crate) fn eased(from: u8, to: u8, step: u32, steps: u32) -> u8 {
        let t = if steps == 0 { 1.0 } else { (step.min(steps)) as f32 / steps as f32 };
        let e = t * t * (3.0 - 2.0 * t);
        (from as f32 + (to as f32 - from as f32) * e).round().clamp(0.0, 255.0) as u8
    }

    /// The window's style before the fade, and whether it had to be made layered.
    pub(crate) struct Faded {
        hwnd: isize,
        original: isize,
    }

    /// Make the window layered at `alpha` (0 = invisible) without changing anything else. Returns what to restore.
    pub(crate) fn begin(hwnd: isize, alpha: u8) -> Faded {
        // SAFETY: style read/write and alpha on a window handle; only WS_EX_LAYERED is added, the rest is kept.
        unsafe {
            let original = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if original & WS_EX_LAYERED == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, original | WS_EX_LAYERED);
            }
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            Faded { hwnd, original }
        }
    }

    /// Fade from `from` to `to` over `ms` milliseconds.
    pub(crate) fn run(f: &Faded, from: u8, to: u8, ms: u64) {
        let steps = ((ms / FRAME.as_millis() as u64).max(1)) as u32;
        for i in 1..=steps {
            // SAFETY: as in `begin`.
            unsafe {
                SetLayeredWindowAttributes(f.hwnd, 0, eased(from, to, i, steps), LWA_ALPHA);
            }
            std::thread::sleep(FRAME);
        }
    }

    /// Full opacity and the original style back.
    pub(crate) fn end(f: Faded) {
        // SAFETY: as in `begin`.
        unsafe {
            SetLayeredWindowAttributes(f.hwnd, 0, 255, LWA_ALPHA);
            if f.original & WS_EX_LAYERED == 0 {
                SetWindowLongPtrW(f.hwnd, GWL_EXSTYLE, f.original);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_fade_eases_from_start_to_end() {
            assert_eq!(super::eased(0, 255, 0, 15), 0);
            assert_eq!(super::eased(0, 255, 15, 15), 255);
            assert_eq!(super::eased(255, 0, 15, 15), 0);
            let mid = super::eased(0, 255, 7, 15);
            assert!((100..160).contains(&mid), "{mid}");
            // slow at the ends: the first step moves less than an even step would
            assert!(super::eased(0, 255, 1, 15) < 255 / 15);
            assert_eq!(super::eased(0, 255, 99, 15), 255, "past the end stays at the end");
        }

        /// Live, by hand, on a Notepad window this test opens and closes itself (never on Spotify):
        /// `cargo test --lib fade_on_notepad -- --ignored --nocapture`.
        #[test]
        #[ignore = "opens a Notepad window; run by hand"]
        fn fade_on_notepad() {
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW as Get, PostMessageW, GWL_EXSTYLE, WM_CLOSE};
            let before_windows = notepad_windows();
            let _ = std::process::Command::new("notepad.exe").spawn().unwrap();
            let mut hwnd = 0isize;
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if let Some(h) = notepad_windows().into_iter().find(|h| !before_windows.contains(h)) {
                    hwnd = h;
                    break;
                }
            }
            assert!(hwnd != 0, "no new Notepad window");
            std::thread::sleep(std::time::Duration::from_millis(500));
            let before = unsafe { Get(HWND(hwnd), GWL_EXSTYLE) };
            let t = std::time::Instant::now();
            let f = super::begin(hwnd, 255);
            super::run(&f, 255, 0, 250);
            super::run(&f, 0, 255, 250);
            super::end(f);
            let after = unsafe { Get(HWND(hwnd), GWL_EXSTYLE) };
            println!("FADE out+in took {} ms; style restored: {}", t.elapsed().as_millis(), before == after);
            // close only the window this test opened
            unsafe {
                let _ = PostMessageW(HWND(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }

        /// Visible top-level windows of class "Notepad".
        fn notepad_windows() -> Vec<isize> {
            use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, IsWindowVisible};
            unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
                let out = &mut *(l.0 as *mut Vec<isize>);
                let mut c = [0u16; 32];
                let n = GetClassNameW(h, &mut c);
                if String::from_utf16_lossy(&c[..n.max(0) as usize]) == "Notepad" && IsWindowVisible(h).as_bool() {
                    out.push(h.0);
                }
                BOOL(1)
            }
            let mut out: Vec<isize> = Vec::new();
            unsafe {
                let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut _ as isize));
            }
            out
        }
    }
}

/// Fill the word list from Spotify's library in the background (once a day, only when Spotify is open).
pub(crate) fn learn_library_soon() {
    #[cfg(target_os = "windows")]
    std::thread::spawn(spotify_ui::learn_library);
}

/// Is an app registered for this player's address scheme (`spotify:` / `applemusic:`)?
#[cfg(target_os = "windows")]
fn protocol_registered(player: &str) -> bool {
    let key = if player == PLAYER_APPLE_MUSIC { r"HKCR\applemusic" } else { r"HKCR\spotify" };
    crate::no_window::command("reg")
        .args(["query", key])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Open an address through the shell's own opener, never through `cmd`: the argument is one value, so nothing
/// in it can be read as a second command.
/// Open an address through a separate `explorer.exe` process: a fresh caller with its own COM and window state,
/// the path that reached Spotify when links from inside NEXUS were ignored.
#[cfg(target_os = "windows")]
fn open_address_in_new_process(address: &str) -> Result<(), String> {
    crate::no_window::command("explorer.exe")
        .arg(address)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("I couldn't open that, sir: {e}"))
}

#[cfg(target_os = "windows")]
fn open_address(address: &str) -> Result<(), String> {
    // The shell's own opener directly: one value, nothing in it can be read as a second command, and Spotify reacts
    // in about 0.5 s against about 1.7 s through explorer.exe (measured 2026-12-09). explorer.exe stays as the fallback.
    if crate::app_registry::launch_shell_execute(address).is_ok() {
        return Ok(());
    }
    crate::no_window::command("explorer.exe")
        .arg(address)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("I couldn't open that, sir: {e}"))
}

#[cfg(target_os = "windows")]
fn send_windows_media_key(vk: u8) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
    unsafe {
        // Key down
        keybd_event(vk, 0, Default::default(), 0);
        // Key up
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
    Ok(())
}

/// The 100 Hindi/Telugu test songs and the test voice, for other modules' measurements (song_resolve).
#[cfg(all(test, target_os = "windows"))]
pub(crate) fn test_songs() -> &'static [(&'static str, &'static str, &'static str)] {
    tests::SONGS
}
#[cfg(all(test, target_os = "windows"))]
pub(crate) async fn speech_for_test(parts: &[(String, &str)], speed: f64) -> Result<Vec<i16>, String> {
    tests::speech_16k(parts, speed).await
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn test_normalize_player_name() {
        assert_eq!(normalize_player_name("spotify"), PLAYER_SPOTIFY);
        assert_eq!(normalize_player_name("SPOTIFY"), PLAYER_SPOTIFY);
        assert_eq!(normalize_player_name("apple music"), PLAYER_APPLE_MUSIC);
        assert_eq!(normalize_player_name("Apple Music"), PLAYER_APPLE_MUSIC);
        assert_eq!(normalize_player_name("apple"), PLAYER_APPLE_MUSIC);
        assert_eq!(normalize_player_name("music"), PLAYER_APPLE_MUSIC);
    }

    #[test]
    fn test_player_display_name() {
        assert_eq!(player_display_name(PLAYER_SPOTIFY), "Spotify");
        assert_eq!(player_display_name(PLAYER_APPLE_MUSIC), "Apple Music");
    }

    #[test]
    fn test_resolve_player_explicit() {
        assert_eq!(resolve_player(Some("spotify")), "spotify");
        assert_eq!(resolve_player(Some("apple music")), "apple_music");
    }

    #[test]
    fn the_saved_default_player_is_read_from_settings_and_junk_is_ignored() {
        assert_eq!(player_from_settings(r#"{"defaultMusicPlayer":"apple_music"}"#).as_deref(), Some(PLAYER_APPLE_MUSIC));
        assert_eq!(player_from_settings(r#"{"defaultMusicPlayer":"Spotify"}"#).as_deref(), Some(PLAYER_SPOTIFY));
        assert_eq!(player_from_settings(r#"{"defaultMusicPlayer":"  "}"#), None);
        assert_eq!(player_from_settings(r#"{"defaultMusicPlayer":5}"#), None);
        assert_eq!(player_from_settings(r#"{"other":1}"#), None);
        assert_eq!(player_from_settings("not json"), None);
    }

    #[test]
    fn a_spoken_title_can_never_add_shell_or_url_syntax() {
        assert_eq!(encode_component("R&B"), "R%26B");
        assert_eq!(encode_component("rock & roll"), "rock%20%26%20roll");
        assert_eq!(encode_component("50% off; calc | x ^ y"), "50%25%20off%3B%20calc%20%7C%20x%20%5E%20y");
        assert_eq!(encode_component("  Despacito  "), "Despacito");
        assert_eq!(encode_component("caf\u{e9}"), "caf%C3%A9");
        assert_eq!(encode_component("AC-DC_live.v2~"), "AC-DC_live.v2~");
        for evil in ["a&calc", "a|b", "a\"b", "a'b", "a<b>", "a^b", "a%b", "a;b", "a`b", "a$b", "a(b)", "a\nb"] {
            let e = encode_component(evil);
            assert!(e.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '%' | '-' | '_' | '.' | '~')), "{evil} -> {e}");
        }
        assert_eq!(spotify_search_uri("R&B hits"), "spotify:search:R%26B%20hits");
        assert_eq!(apple_music_search_url("R&B hits"), "https://music.apple.com/search?term=R%26B%20hits");
    }

    fn all_installed(_: &str) -> bool { true }
    fn none_installed(_: &str) -> bool { false }

    #[test]
    fn transport_phrases_send_the_right_media_key() {
        for (action, key) in [("play_pause", VK_PLAY_PAUSE), ("toggle", VK_PLAY_PAUSE), ("pause", VK_PLAY_PAUSE),
            ("next", VK_NEXT), ("skip", VK_NEXT), ("previous", VK_PREV), ("prev", VK_PREV), ("stop", VK_STOP)] {
            match plan_windows(action, None, PLAYER_SPOTIFY, "Spotify", none_installed) {
                WinPlan::Key(k, said) => {
                    assert_eq!(k, key, "{action}");
                    assert!(said.ends_with("sir."), "{said}");
                }
                other => panic!("{action}: {other:?}"),
            }
        }
        // plain "play" with nothing to search for is the play/pause key, and it says so
        assert!(matches!(plan_windows("play", None, PLAYER_SPOTIFY, "Spotify", none_installed), WinPlan::Key(VK_PLAY_PAUSE, _)));
        assert!(matches!(plan_windows("play", Some("  "), PLAYER_SPOTIFY, "Spotify", none_installed), WinPlan::Key(VK_PLAY_PAUSE, _)));
    }

    #[test]
    fn playing_a_title_on_spotify_presses_play_and_apple_music_stays_a_search() {
        assert_eq!(
            plan_windows("play", Some("bohemian rhapsody"), PLAYER_SPOTIFY, "Spotify", all_installed),
            WinPlan::SpotifyPlay(Some("bohemian rhapsody".into()))
        );
        // nothing named: resume with the player's own Play button when Spotify is there, else the key
        assert_eq!(plan_windows("play", None, PLAYER_SPOTIFY, "Spotify", all_installed), WinPlan::SpotifyPlay(None));
        match plan_windows("play", Some("x"), PLAYER_APPLE_MUSIC, "Apple Music", all_installed) {
            WinPlan::Open(_, said) => assert!(!said.to_lowercase().contains("playing"), "must not claim playback: {said}"),
            other => panic!("{other:?}"),
        }
        // no media key is sent after a search (it would pause whatever is playing)
        let plan = plan_windows("play", Some("R&B"), PLAYER_APPLE_MUSIC, "Apple Music", none_installed);
        assert!(matches!(plan, WinPlan::Open(ref a, _) if a == "https://music.apple.com/search?term=R%26B"), "{plan:?}");
    }

    /// The play buttons Spotify really showed for "husn" on the owner's laptop (2026-12-09), in screen order.
    fn husn_page() -> Vec<String> {
        [
            "Play Liked Songs", "Play Mika Singh", "Play Telugu (emotion)", "Play ", "Play Let Her Go x Husn",
            "More options for Let Her Go x Husn", "Husn Anuv Jain", "Play Husn", "More options for Husn", "Play Husn X Choo Lo",
            "Play Let Her Go x Husn - Special Version", "Play Dekho Dekho Kaisi Baatein Yahan Ki Husn",
            "Play Husnn Hai Suhaana New (from \"Coolie No. 1\")", "Play Husn by Anuv Jain", "Play", "Pause",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    #[test]
    fn the_exact_title_wins_over_titles_that_only_contain_the_words() {
        let page = husn_page();
        // The song row is preferred over the card of the same name (2026-12-10: a card can be a playlist).
        assert_eq!(best_play_button(&page, "husn").map(|i| page[i].as_str()), Some("Play Husn by Anuv Jain"));
        assert_eq!(best_play_button(&page, "Husn.").map(|i| page[i].as_str()), Some("Play Husn by Anuv Jain"));
        assert_eq!(best_play_button(&page, "husn by anuv jain").map(|i| page[i].as_str()), Some("Play Husn by Anuv Jain"));
        assert_eq!(best_play_button(&page, "husn by someone else").map(|i| page[i].as_str()), Some("Play Husn by Anuv Jain"), "same song name still plays");
        assert_eq!(first_youtube_video(r#""videoRenderer":{"videoId":"gJLVTKh"#), None, "cut-off page: no panic");
        assert_eq!(best_play_button(&page, "husn x choo lo").map(|i| page[i].as_str()), Some("Play Husn X Choo Lo"));
        assert_eq!(best_play_button(&page, "let her go x husn").map(|i| page[i].as_str()), Some("Play Let Her Go x Husn"));
        assert_eq!(best_play_button(&page, "my liked songs").map(|i| page[i].as_str()), Some("Play Liked Songs"));
        // nothing that matches: no press (the old page of another search must never be played)
        assert_eq!(best_play_button(&page, "bohemian rhapsody"), None);
        // the live accident: words merely contained in a long title never play it
        let podcast = vec!["Play Case 53: The East Area Rapist 1976 (Part 1/6)".to_string()];
        assert_eq!(best_play_button(&podcast, "case area"), None);
        assert_eq!(sound_alike_play_button(&podcast, "case area"), None);
        assert_eq!(best_play_button(&page, ""), None);
        // the player bar's "Play" / "Pause" and labels without "Play " are never titles
        assert_eq!(play_button_title("Play"), None);
        assert_eq!(play_button_title("Play "), None);
        assert_eq!(play_button_title("Pause"), None);
        assert_eq!(play_button_title("Husn Anuv Jain"), None);
        assert_eq!(play_button_title("Play Husn"), Some("Husn"));
        assert!(play_match_score("Husn", "husn") > play_match_score("Husn X Choo Lo", "husn"));
        assert!(play_match_score("Husn X Choo Lo", "husn") > play_match_score("Let Her Go x Husn", "husn"));
    }

    /// The owner's real mishearings of "Husn" (2026-12-09) against the real results page.
    #[test]
    fn a_misheard_title_plays_the_result_that_sounds_like_it_and_nothing_else() {
        let page = husn_page();
        for heard in ["a host no", "host no", "hussin", "Hussin."] {
            assert_eq!(sound_alike_play_button(&page, heard).map(|i| page[i].as_str()), Some("Play Husn"), "{heard}");
        }
        for unrelated in ["a post note", "bohemian rhapsody", "kesariya", "", "a"] {
            assert_eq!(sound_alike_play_button(&page, unrelated), None, "{unrelated}");
        }
        // "plea husn" is fixed before parsing, so it reaches the exact match
        assert_eq!(crate::intent_parser::normalize_phonetic_mishearings("Plea husn."), "play husn");
        assert_eq!(crate::intent_parser::normalize_phonetic_mishearings("plei hussin"), "play hussin");
        assert_eq!(crate::intent_parser::normalize_phonetic_mishearings("plea"), "plea", "a bare word is left alone");
    }

    /// Telling Spotify's results for a search from another page, by the page's own name.
    #[test]
    fn the_results_page_is_recognised_by_its_name() {
        assert!(page_is_search_for("Search for kesariya | Spotify", "kesariya"));
        assert!(page_is_search_for("Search for tum+hi+ho | Spotify", "Tum Hi Ho"));
        assert!(page_is_search_for("Search for raataan+lambiyan | Spotify", "raataan lambiyan."));
        assert!(!page_is_search_for("Search for case+stereo | Spotify", "kesariya"), "the previous search is not this one");
        assert!(!page_is_search_for("Spotify Premium", "kesariya"));
        assert!(!page_is_search_for("Search for kesariya | Spotify", ""));
    }

    /// "on" heard as "and" / "in" (owner's clip: "play Hussn and Spotify") still names the player.
    #[test]
    fn on_heard_as_and_still_names_the_player() {
        use crate::intent_parser::{parse_deterministic, ParsedIntent};
        for (said, q, p) in [("play hussn and spotify", "hussn", "spotify"), ("play husn in spotify", "husn", "spotify"),
            ("play kesariya from youtube", "kesariya", "youtube"), ("play rock and roll on apple music", "rock and roll", "apple music")] {
            let got = parse_deterministic(said).map(|r| r.intent);
            assert!(matches!(&got, Some(ParsedIntent::PlayMusic { query: Some(ref gq), player: Some(ref gp) }) if gq == q && gp == p),
                "{said}: {got:?}");
        }
    }

    #[test]
    fn some_music_names_nothing_but_a_title_is_kept() {
        for generic in ["the music for me", "some songs", "something good", "music", "a song please", "  ", "my music."] {
            assert_eq!(real_query(Some(generic)), None, "{generic}");
        }
        assert_eq!(real_query(None), None);
        for title in ["husn", "Husn by Anuv Jain", "my liked songs", "Tum Hi Ho", "the weeknd"] {
            assert_eq!(real_query(Some(title)).as_deref(), Some(title), "{title}");
        }
        assert_eq!(real_query(Some("husn.")).as_deref(), Some("husn"));
    }

    #[test]
    fn youtube_is_its_own_player() {
        assert_eq!(normalize_player_name("youtube"), PLAYER_YOUTUBE);
        assert_eq!(normalize_player_name("YouTube Music"), PLAYER_YOUTUBE);
        assert_eq!(normalize_player_name("you tube"), PLAYER_YOUTUBE);
        assert_eq!(player_display_name(PLAYER_YOUTUBE), "YouTube");
        assert_eq!(youtube_results_url("husn & co"), "https://www.youtube.com/results?search_query=husn%20%26%20co");
    }

    #[test]
    fn the_first_real_video_is_read_from_a_results_page() {
        let page = concat!(
            r#"..."adSlotRenderer":{"videoId":"ADADADADADA"}..."#,
            r#""reelItemRenderer":{"videoId":"SHORTSHORT1"}..."#,
            r#""videoRenderer":{"videoId":"gJLVTKhTnog","thumbnail":{},"title":{"runs":[{"text":"Anuv Jain - HUSN (Official Video) & more \"live\""}]}}"#,
            r#""videoRenderer":{"videoId":"0IIJxkDtkHY","title":{"runs":[{"text":"second"}]}}"#
        );
        assert_eq!(
            first_youtube_video(page),
            Some(("gJLVTKhTnog".to_string(), "Anuv Jain - HUSN (Official Video) & more \"live\"".to_string()))
        );
        // an id that is not 11 safe characters is skipped, never turned into an address
        let bad = r#""videoRenderer":{"videoId":"abc\"onload"}"videoRenderer":{"videoId":"0IIJxkDtkHY","title":{"runs":[{"text":"ok"}]}}"#;
        assert_eq!(first_youtube_video(bad).map(|(id, _)| id).as_deref(), Some("0IIJxkDtkHY"));
        assert_eq!(first_youtube_video("<html>consent</html>"), None);
        // a page without a title still gives the video
        assert_eq!(first_youtube_video(r#""videoRenderer":{"videoId":"gJLVTKhTnog"}"#), Some(("gJLVTKhTnog".into(), String::new())));
    }

    #[test]
    fn a_missing_player_is_said_not_pretended() {
        assert!(matches!(plan_windows("open", None, PLAYER_SPOTIFY, "Spotify", none_installed), WinPlan::Refuse(ref s) if s.contains("isn't installed")));
        assert!(matches!(plan_windows("play", Some("x"), PLAYER_SPOTIFY, "Spotify", none_installed), WinPlan::Refuse(_)));
        assert_eq!(plan_windows("open", None, PLAYER_SPOTIFY, "Spotify", all_installed), WinPlan::Open("spotify:".into(), "Opened Spotify, sir.".into()));
        // Apple Music falls back to the web page and says so
        assert!(matches!(plan_windows("open", None, PLAYER_APPLE_MUSIC, "Apple Music", none_installed),
            WinPlan::Open(ref a, ref s) if a == "https://music.apple.com" && s.contains("browser")));
        assert_eq!(plan_windows("open", None, PLAYER_APPLE_MUSIC, "Apple Music", all_installed),
            WinPlan::Open("applemusic:".into(), "Opened Apple Music, sir.".into()));
    }

    /// Live probe (run with `--ignored --nocapture`): which players this PC has, and how the usual phrases parse.
    #[test]
    #[ignore = "reads the registry of the real machine; run by hand"]
    fn live_probe_players_and_phrases() {
        #[cfg(target_os = "windows")]
        println!("[PROOF] spotify registered={} applemusic registered={}", protocol_registered(PLAYER_SPOTIFY), protocol_registered(PLAYER_APPLE_MUSIC));
        for phrase in ["play despacito", "play bohemian rhapsody on spotify", "play the song despacito", "play some music", "next song",
            "pause", "open spotify", "play despacito by luis fonsi", "play rock and roll on apple music", "shuffle my liked songs"] {
            let r = crate::intent_parser::parse_deterministic(phrase);
            println!("[PROOF] {phrase:?} -> {:?}", r.map(|x| x.intent));
        }
    }

    #[test]
    fn bare_play_title_is_music_but_pronouns_transport_words_and_videos_are_not() {
        use crate::intent_parser::{is_music_title, parse_deterministic, ParsedIntent};
        for title in ["despacito", "bohemian rhapsody", "despacito by luis fonsi", "the weeknd", "believer imagine dragons", "arijit singh songs"] {
            assert!(is_music_title(title), "{title}");
        }
        for not in ["it", "that", "again", "pause", "next", "the next song", "previous track", "something", "music", "",
            "minecraft", "the video on youtube", "a movie", "chess online", "episode 4", "twitch stream"] {
            assert!(!is_music_title(not), "{not:?}");
        }
        assert!(!is_music_title(&"word ".repeat(13)), "a whole sentence is not a title");
        let play = |t: &str| parse_deterministic(t).map(|r| r.intent);
        assert!(matches!(play("play despacito"), Some(ParsedIntent::PlayMusic { query: Some(ref q), player: None }) if q == "despacito"));
        assert!(matches!(play("play despacito by luis fonsi"), Some(ParsedIntent::PlayMusic { query: Some(ref q), .. }) if q == "despacito by luis fonsi"));
        assert!(matches!(play("put on believer"), Some(ParsedIntent::PlayMusic { query: Some(ref q), .. }) if q == "believer"));
        // the exact forms keep winning
        assert!(matches!(play("play"), Some(ParsedIntent::MediaPlayPause)));
        assert!(matches!(play("play/pause"), Some(ParsedIntent::MediaPlayPause)));
        assert!(matches!(play("play bohemian rhapsody on spotify"), Some(ParsedIntent::PlayMusic { player: Some(ref p), .. }) if p == "spotify"));
        assert!(matches!(play("play some music"), Some(ParsedIntent::PlayMusic { query: None, .. })));
        // not music: never claimed as music
        assert!(!matches!(play("play minecraft"), Some(ParsedIntent::PlayMusic { .. })));
        assert!(!matches!(play("play the video on youtube"), Some(ParsedIntent::PlayMusic { .. })));
        // a named title on YouTube is a play command for the YouTube player (it used to fall through to chat)
        for (said, q) in [("play husn on youtube", "husn"), ("play husn by anuv jain on youtube music", "husn by anuv jain"),
            ("watch tum hi ho on youtube", "tum hi ho")] {
            assert!(matches!(play(said), Some(ParsedIntent::PlayMusic { query: Some(ref got), player: Some(ref p) })
                if got == q && normalize_player_name(p) == PLAYER_YOUTUBE), "{said}: {:?}", play(said));
        }
        assert!(!matches!(play("play it again"), Some(ParsedIntent::PlayMusic { .. })));
    }

    /// Live, by hand: really plays music on this PC. `NEXUS_LIVE_PLAY="spotify:tum hi ho"` (or `youtube:...`,
    /// `spotify:` for resume), then `cargo test --lib live_play -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "plays music on the real machine; run by hand"]
    async fn live_play() {
        let spec = std::env::var("NEXUS_LIVE_PLAY").unwrap_or_else(|_| "spotify:".into());
        let (player, query) = spec.split_once(':').unwrap_or(("spotify", ""));
        let start = std::time::Instant::now();
        let said = execute_media_action("play", Some(query), Some(player)).await;
        println!("{player} '{query}' -> {said:?} in {} ms", start.elapsed().as_millis());
    }

    /// Live, by hand: how long one scan of Spotify's buttons takes, and which parts.
    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "reads the real Spotify window; run by hand"]
    fn live_scan_timing() {
        let t = std::time::Instant::now();
        let a = uiautomation::UIAutomation::new().unwrap();
        println!("automation ready {} ms", t.elapsed().as_millis());
        for i in 0..3 {
            let t = std::time::Instant::now();
            let pids = spotify_ui::pids_for_test();
            let p = t.elapsed().as_millis();
            let n = spotify_ui::buttons_for_test(&a).len();
            println!("scan {i}: pids {p} ms, total {} ms, {n} buttons", t.elapsed().as_millis());
            let _ = pids;
        }
    }

    /// Live, by hand: several songs in a row in ONE process (reused worker threads, like the app, where links after
    /// the first were ignored). `cargo test --lib live_play_sequence -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "plays music on the real machine; run by hand"]
    async fn live_play_sequence() {
        for q in ["kesariya", "tum hi ho", "raataan lambiyan", "husn", "apna bana le"] {
            let start = std::time::Instant::now();
            let said = execute_media_action("play", Some(q), Some("spotify")).await;
            #[cfg(target_os = "windows")]
            let now = spotify_ui::media_status();
            #[cfg(not(target_os = "windows"))]
            let now: Option<(bool, String)> = None;
            println!("SEQ {q:18} -> {said:?} in {:>5} ms; Windows says {now:?}", start.elapsed().as_millis());
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        }
    }

    /// Live, by hand: what the user SEES during "play X". A Notepad window this test opens stands in for the user's
    /// app; every 10 ms the foreground window, Spotify's main window (visible, minimised, alpha, above Notepad or not)
    /// and the mini player are sampled, and each change is printed with its time. Two songs, so the common case (a
    /// song already playing) is covered. `cargo test --lib live_transition_timeline -- --ignored --nocapture`.
    #[cfg(target_os = "windows")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "plays music and moves windows on the real machine; run by hand"]
    async fn live_transition_timeline() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let before: Vec<isize> = timeline::top_windows().into_iter().filter(|w| w.class == "Notepad").map(|w| w.hwnd).collect();
        let _ = std::process::Command::new("notepad.exe").spawn().unwrap();
        let mut np = 0isize;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Some(w) = timeline::top_windows().into_iter().find(|w| w.class == "Notepad" && w.visible && !before.contains(&w.hwnd)) {
                np = w.hwnd;
                break;
            }
        }
        assert!(np != 0, "no new Notepad window");
        std::thread::sleep(std::time::Duration::from_millis(600));
        crate::app_registry::focus_window(np);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let rec = std::thread::spawn(move || timeline::record(np, &s2));
        for q in ["kesariya", "tum hi ho"] {
            let t = std::time::Instant::now();
            println!("---- play {q} at {} ms", timeline::now_ms());
            let said = execute_media_action("play", Some(q), Some("spotify")).await;
            println!("---- {q}: {said:?} after {} ms", t.elapsed().as_millis());
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            // the user goes back to typing in their app before the next song
            crate::app_registry::focus_window(np);
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        stop.store(true, Ordering::SeqCst);
        let _ = rec.join();
        unsafe {
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(HWND(np), windows::Win32::UI::WindowsAndMessaging::WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    #[cfg(target_os = "windows")]
    mod timeline {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;

        pub struct Win {
            pub hwnd: isize,
            pub pid: u32,
            pub class: String,
            pub visible: bool,
            pub iconic: bool,
            pub w: i32,
            pub h: i32,
            pub titled: bool,
        }

        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        pub fn now_ms() -> u128 {
            START.get_or_init(std::time::Instant::now).elapsed().as_millis()
        }

        /// Top-level windows in z-order, topmost first.
        pub fn top_windows() -> Vec<Win> {
            unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
                let out = &mut *(l.0 as *mut Vec<Win>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, &mut pid);
                let mut c = [0u16; 64];
                let n = GetClassNameW(h, &mut c);
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                out.push(Win {
                    hwnd: h.0,
                    pid,
                    class: String::from_utf16_lossy(&c[..n.max(0) as usize]),
                    visible: IsWindowVisible(h).as_bool(),
                    iconic: IsIconic(h).as_bool(),
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    titled: GetWindowTextLengthW(h) > 0,
                });
                BOOL(1)
            }
            let mut v = Vec::new();
            unsafe {
                let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
            }
            v
        }

        #[link(name = "user32")]
        extern "system" {
            fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
            fn GetLayeredWindowAttributes(hwnd: isize, key: *mut u32, alpha: *mut u8, flags: *mut u32) -> i32;
        }

        fn alpha(h: isize) -> Option<u8> {
            unsafe {
                if GetWindowLongPtrW(h, -20) & 0x0008_0000 == 0 {
                    return None;
                }
                let (mut key, mut a, mut flags) = (0u32, 0u8, 0u32);
                if GetLayeredWindowAttributes(h, &mut key, &mut a, &mut flags) != 0 && flags & 0x2 != 0 {
                    Some(a)
                } else {
                    None
                }
            }
        }

        pub fn record(np: isize, stop: &std::sync::atomic::AtomicBool) {
            let mut pids = crate::media_player::spotify_ui::pids_for_test();
            let mut last = String::new();
            let mut tick = 0u32;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                tick += 1;
                if tick % 100 == 0 {
                    pids = crate::media_player::spotify_ui::pids_for_test();
                }
                let all = top_windows();
                let fg = unsafe { GetForegroundWindow().0 };
                let spot: Vec<&Win> = all.iter().filter(|w| pids.contains(&w.pid) && w.class == "Chrome_WidgetWin_1" && w.titled).collect();
                let main = spot.iter().find(|w| w.iconic || (w.w >= 800 && w.h >= 500));
                let mini = spot.iter().find(|w| w.visible && !w.iconic && w.w < 800 && w.w > 100);
                let fg_label = if fg == np {
                    "NOTEPAD".to_string()
                } else if main.is_some_and(|m| m.hwnd == fg) {
                    "spotify-main".into()
                } else if mini.is_some_and(|m| m.hwnd == fg) {
                    "spotify-mini".into()
                } else {
                    all.iter().find(|w| w.hwnd == fg).map(|w| format!("other:{}", w.class)).unwrap_or("none".into())
                };
                let pos = |h: isize| all.iter().position(|w| w.hwnd == h).unwrap_or(usize::MAX);
                let main_s = match main {
                    None => "absent".to_string(),
                    Some(m) => {
                        let place = if m.iconic {
                            "minimised"
                        } else if !m.visible {
                            "hidden"
                        } else if pos(m.hwnd) < pos(np) {
                            "ABOVE notepad"
                        } else {
                            "below notepad"
                        };
                        match alpha(m.hwnd) {
                            Some(a) => format!("{place} alpha={a:>3}"),
                            None => place.to_string(),
                        }
                    }
                };
                let a_bucket = |s: &str| {
                    // fades change alpha every frame: log fade start/end, not every step
                    s.split(" alpha=").next().unwrap_or(s).to_string()
                        + if s.contains("alpha=  0") { " alpha=0" } else if s.contains("alpha=255") { " alpha=255" } else if s.contains("alpha=") { " fading" } else { "" }
                };
                let state = format!("focus={fg_label:16} main={:28} mini={}", a_bucket(&main_s), if mini.is_some() { "shown" } else { "-" });
                if state != last {
                    println!("{:>6} ms  {state}", now_ms());
                    last = state;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }

    /// Live, by hand: 100 Hindi and Telugu song names, each said "Play <name>" by a Microsoft Hindi or Telugu voice,
    /// through the same steps as the app (recogniser with the word list, filter, parser, Spotify, the Hindi/Telugu
    /// second reading), judged by what Windows says is playing afterwards. Pass 1 at normal speed starts with an empty
    /// word list (songs never played); pass 2, fast, runs after pass 1 filled it (songs played before).
    /// Run with an empty data folder and the Groq key:
    /// `$env:APPDATA=<empty dir>; with_groq_key.ps1 <test exe> live_song_measurement --ignored --nocapture`.
    /// Optional `NEXUS_SONGS=10` limits the list (a quick check).
    #[cfg(target_os = "windows")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "plays 200 songs on Spotify and calls Groq; run by hand"]
    async fn live_song_measurement() {
        let key = std::env::var("GROQ_API_KEY").expect("GROQ_API_KEY");
        // The app's own lines for what was pressed and why (media_player, spotify_ui, stt).
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("warn,nexus_lib::media_player=info,nexus_lib::stt=info"))
            .with_target(false)
            .without_time()
            .try_init();
        let limit: usize = std::env::var("NEXUS_SONGS").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
        let songs: Vec<(&str, &str, &str)> = SONGS.iter().take(limit).copied().collect();
        let client = crate::stt::shared_client();
        let mut rows: Vec<(String, &str, &str, String)> = Vec::new(); // pass, lang, title, outcome
        // A: an Indian-English voice says the whole "Play <title>" (closest to the owner). B: that voice says "Play", a
        // native Hindi/Telugu voice says the name in its own script. Each normal and 15 % faster.
        let passes = [("A-normal", false, 1.0), ("A-fast", false, 1.15), ("B-normal", true, 1.0), ("B-fast", true, 1.15)];
        // The user is working in another app (a Notepad this test opens), so the focus keeper runs as in real use.
        let before_np: Vec<isize> = timeline::top_windows().into_iter().filter(|w| w.class == "Notepad").map(|w| w.hwnd).collect();
        let _ = std::process::Command::new("notepad.exe").spawn();
        let mut np = 0isize;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Some(w) = timeline::top_windows().into_iter().find(|w| w.class == "Notepad" && w.visible && !before_np.contains(&w.hwnd)) {
                np = w.hwnd;
                break;
            }
        }
        let mut stopped = false;
        for (pass, native, speed) in passes {
            if stopped {
                break;
            }
            println!("==== pass {pass}: {} songs", songs.len());
            for (i, (lang, title, script)) in songs.iter().enumerate() {
                // Protect Spotify: give it time, and stop the whole run the moment it is not answering or a search
                // link is stuck (2026-12-10: links piled up and Spotify froze).
                let mut ok = Err(String::new());
                for _ in 0..10 {
                    ok = spotify_ui::can_take_a_search();
                    if ok.is_ok() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                if let Err(e) = ok {
                    println!("!!!! STOPPED before {title} ({pass}): {e} (stuck links: {})", spotify_ui::stuck_links());
                    stopped = true;
                    break;
                }
                if np != 0 {
                    crate::app_registry::focus_window(np);
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                }
                // en-IN-PrabhatNeural's "Play" was heard as "Lay" / "Like" (a voice artifact): Neerja says it.
                let en = "en-IN-NeerjaNeural";
                let nat = if *lang == "hi" { if i % 2 == 0 { "hi-IN-MadhurNeural" } else { "hi-IN-SwaraNeural" } } else if i % 2 == 0 { "te-IN-MohanNeural" } else { "te-IN-ShrutiNeural" };
                let parts: Vec<(String, &str)> = if native {
                    vec![("Play".to_string(), en), (script.to_string(), nat)]
                } else {
                    vec![(format!("Play {title}"), en)]
                };
                let samples = match speech_16k(&parts, speed).await {
                    Ok(s) => s,
                    Err(e) => {
                        println!("{pass:10} {lang} {title:32} SPEECH-ERROR {e}");
                        rows.push((pass.into(), lang, title, "speech-error".into()));
                        continue;
                    }
                };
                let t0 = std::time::Instant::now();
                let prompt = crate::vocabulary::prompt().or(Some(crate::stt_groq::NEUTRAL_DECODER_PROMPT));
                let raw = match crate::stt_groq::transcribe_with_groq(&samples, &key, &client, prompt).await {
                    Ok(t) => t,
                    Err(e) => format!("<stt error: {e}>"),
                };
                let heard = crate::stt::filter_transcript_counted(&raw);
                if heard.is_empty() {
                    let rms = (samples.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
                    println!("    empty: raw {raw:?}, {} samples, rms {rms:.0}", samples.len());
                }
                let parsed = crate::intent_parser::parse_deterministic(&heard).map(|r| r.intent);
                let Some(crate::intent_parser::ParsedIntent::PlayMusic { query, player }) = parsed else {
                    println!("{pass:10} {lang} {title:32} NOT-A-PLAY  heard {heard:?}");
                    rows.push((pass.into(), lang, title, "not-a-play".into()));
                    continue;
                };
                let before = spotify_ui::media_status();
                let first = execute_media_action("play", query.as_deref(), player.as_deref()).await;
                let mut tried = query.clone().unwrap_or_default();
                let mut second = String::new();
                if last_play_not_found() {
                    let known = crate::vocabulary::names();
                    let already_known = query.as_deref().is_some_and(|q| known.iter().any(|n| n.eq_ignore_ascii_case(q.trim())));
                    if !already_known {
                        let reheard = crate::stt::reheard_names_of(&samples, &key).await;
                        if let Some(h) = reheard.first() {
                            let name = crate::vocabulary::closest_known(&reheard).unwrap_or_else(|| crate::vocabulary::plain_spelling(h));
                            if !name.trim().is_empty() && !name.trim().eq_ignore_ascii_case(tried.trim()) {
                                second = name.clone();
                                tried = name.clone();
                                let _ = execute_media_action("play", Some(&name), player.as_deref()).await;
                            }
                        }
                    }
                }
                let after = spotify_ui::media_status();
                let now_title = after.as_ref().filter(|(playing, _)| *playing).map(|(_, t)| t.clone()).unwrap_or_default();
                let changed = after != before;
                let right = same_song(&now_title, title);
                let outcome = if right && (changed || before.as_ref().is_some_and(|(_, t)| same_song(t, title))) {
                    "RIGHT"
                } else if !changed || now_title.is_empty() || last_play_not_found() {
                    "NOTHING"
                } else {
                    "WRONG"
                };
                println!(
                    "{pass:10} {lang} {title:32} {outcome:7} heard {heard:?} tried {tried:?}{} now {now_title:?} {} ms{}",
                    if second.is_empty() { String::new() } else { format!(" (second reading {second:?})") },
                    t0.elapsed().as_millis(),
                    match &first { Err(e) => format!(" err {e}"), _ => String::new() }
                );
                rows.push((pass.into(), lang, title, outcome.into()));
                tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            }
        }
        if np != 0 {
            unsafe {
                use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(HWND(np), windows::Win32::UI::WindowsAndMessaging::WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        println!("==== summary");
        for pass in ["A-normal", "A-fast", "B-normal", "B-fast"] {
            for lang in ["hi", "te"] {
                let r: Vec<&(String, &str, &str, String)> = rows.iter().filter(|x| x.0 == pass && x.1 == lang).collect();
                let n = |o: &str| r.iter().filter(|x| x.3 == o).count();
                println!(
                    "{pass:10} {lang}: {} songs, right {}, nothing {}, wrong {}, not a play {}, speech error {}",
                    r.len(), n("RIGHT"), n("NOTHING"), n("WRONG"), n("not-a-play"), n("speech-error")
                );
            }
        }
    }

    /// Is Windows' "now playing" title this song? The same title in any spelling, optionally followed by what
    /// Spotify adds in brackets or after a dash ("Kesariya (From \"Brahmastra\")", "Pal - From ..."), but NOT a longer
    /// title ("Tum Hi Ho Bandhu" is another song). Strict on purpose: this is the judge.
    #[cfg(target_os = "windows")]
    fn same_song(now: &str, title: &str) -> bool {
        let base = now.split(['(', '[']).next().unwrap_or(now);
        let base = base.split(" - ").next().unwrap_or(base);
        let (a, b) = (fold_spelling(&norm(base)), fold_spelling(&norm(title)));
        !b.is_empty() && (a == b || a.replace(' ', "") == b.replace(' ', ""))
    }

    /// "Play <name>" from Edge voices as the microphone would give it: 16 kHz mono, 0.3 s of quiet each side.
    #[cfg(target_os = "windows")]
    pub(crate) async fn speech_16k(parts: &[(String, &str)], speed: f64) -> Result<Vec<i16>, String> {
        let mut pcm: Vec<f32> = Vec::new();
        let mut rate = 24_000u32;
        for (k, (text, voice)) in parts.iter().enumerate() {
            let (p, r, _) = crate::tts_edge::synthesize_to_pcm(text, voice).await?;
            rate = r;
            if k > 0 {
                pcm.extend(std::iter::repeat(0.0).take((r as usize) / 12)); // ~80 ms between the words
            }
            pcm.extend(p);
        }
        // 16 kHz, `speed` faster (a plain resample: faster and a little higher, like hurried speech)
        let ratio = rate as f64 * speed / 16_000.0;
        let n = (pcm.len() as f64 / ratio) as usize;
        let mut out = vec![0i16; 4800];
        for i in 0..n {
            let x = i as f64 * ratio;
            let j = x as usize;
            let f = x - j as f64;
            let a = pcm.get(j).copied().unwrap_or(0.0) as f64;
            let b = pcm.get(j + 1).copied().unwrap_or(a as f32) as f64;
            out.push(((a + (b - a) * f) * 32767.0 * 0.8) as i16);
        }
        out.extend(std::iter::repeat(0).take(4800));
        Ok(out)
    }

    /// (language, title as Spotify lists it, title in its own script for the voice). Popular songs across decades
    /// and spelling styles; not the owner's list, so nothing here was tuned on.
    #[cfg(target_os = "windows")]
    pub(crate) const SONGS: &[(&str, &str, &str)] = &[
        ("hi", "Kesariya", "केसरिया"), ("hi", "Tum Hi Ho", "तुम ही हो"), ("hi", "Channa Mereya", "चन्ना मेरेया"),
        ("hi", "Raataan Lambiyan", "रातां लंबियां"), ("hi", "Apna Bana Le", "अपना बना ले"), ("hi", "Husn", "हुस्न"),
        ("hi", "Tum Se Hi", "तुम से ही"), ("hi", "Agar Tum Saath Ho", "अगर तुम साथ हो"), ("hi", "Shayad", "शायद"),
        ("hi", "Kal Ho Naa Ho", "कल हो ना हो"), ("hi", "Ae Dil Hai Mushkil", "ऐ दिल है मुश्किल"),
        ("hi", "Tujhe Kitna Chahne Lage", "तुझे कितना चाहने लगे"), ("hi", "Pehle Bhi Main", "पहले भी मैं"),
        ("hi", "Chaleya", "चलेया"), ("hi", "Heeriye", "हीरिये"), ("hi", "Satranga", "सतरंगा"),
        ("hi", "Phir Bhi Tumko Chaahunga", "फिर भी तुमको चाहूँगा"), ("hi", "Hawayein", "हवाएं"), ("hi", "Bekhayali", "बेख़याली"),
        ("hi", "Kabira", "कबीरा"), ("hi", "Ilahi", "इलाही"), ("hi", "Gerua", "गेरुआ"), ("hi", "Khairiyat", "ख़ैरियत"),
        ("hi", "Dil Diyan Gallan", "दिल दियां गल्लां"), ("hi", "Zaalima", "ज़ालिमा"), ("hi", "Tera Ban Jaunga", "तेरा बन जाऊंगा"),
        ("hi", "Pal", "पल"), ("hi", "Jhoome Jo Pathaan", "झूमे जो पठान"), ("hi", "Kun Faya Kun", "कुन फ़या कुन"),
        ("hi", "Tere Vaaste", "तेरे वास्ते"), ("hi", "Ve Maahi", "वे माही"), ("hi", "Kaise Hua", "कैसे हुआ"),
        ("hi", "O Maahi", "ओ माही"), ("hi", "Lut Gaye", "लुट गए"), ("hi", "Mann Mera", "मन मेरा"),
        ("hi", "Phir Le Aaya Dil", "फिर ले आया दिल"), ("hi", "Tum Mile", "तुम मिले"), ("hi", "Pee Loon", "पी लूँ"),
        ("hi", "Sun Raha Hai", "सुन रहा है"), ("hi", "Galliyan", "गलियां"), ("hi", "Muskurane", "मुस्कुराने"),
        ("hi", "Hamari Adhuri Kahani", "हमारी अधूरी कहानी"), ("hi", "Samjhawan", "समझावां"), ("hi", "Janam Janam", "जनम जनम"),
        ("hi", "Hasi", "हँसी"), ("hi", "Dilbaro", "दिलबरो"), ("hi", "Ghungroo", "घुंघरू"), ("hi", "Kalank", "कलंक"),
        ("hi", "Malang", "मलंग"), ("hi", "Maan Meri Jaan", "मान मेरी जान"), ("hi", "Baarishein", "बारिशें"),
        ("hi", "Jo Tum Mere Ho", "जो तुम मेरे हो"), ("hi", "Tere Bin", "तेरे बिन"), ("hi", "Pasoori", "पसूरी"),
        ("hi", "Kya Mujhe Pyaar Hai", "क्या मुझे प्यार है"), ("hi", "Tu Hai Kahan", "तू है कहाँ"), ("hi", "Ranjha", "रांझा"),
        ("hi", "Mere Yaaraa", "मेरे यारा"), ("hi", "Lag Ja Gale", "लग जा गले"), ("hi", "Tujh Mein Rab Dikhta Hai", "तुझ में रब दिखता है"),
        ("te", "Samajavaragamana", "సామజవరగమన"), ("te", "Butta Bomma", "బుట్ట బొమ్మ"), ("te", "Srivalli", "శ్రీవల్లి"),
        ("te", "Oo Antava", "ఊ అంటావా"), ("te", "Naatu Naatu", "నాటు నాటు"), ("te", "Kalaavathi", "కళావతి"),
        ("te", "Inkem Inkem Inkem Kaavaale", "ఇంకేం ఇంకేం ఇంకేం కావాలే"), ("te", "Ramuloo Ramulaa", "రాములో రాములా"),
        ("te", "Saranga Dariya", "సారంగ దరియా"), ("te", "Nee Kannu Neeli Samudram", "నీ కన్ను నీలి సముద్రం"),
        ("te", "Undiporaadhey", "ఉండిపోరాదే"), ("te", "Maate Vinadhuga", "మాటే వినదుగా"), ("te", "Vachinde", "వచ్చిందే"),
        ("te", "Oosupodu", "ఊసుపోదు"), ("te", "Neeli Neeli Aakasam", "నీలి నీలి ఆకాశం"), ("te", "Adiga Adiga", "అడిగా అడిగా"),
        ("te", "Ninnu Kori", "నిన్ను కోరి"), ("te", "Yenti Yenti", "ఏంటి ఏంటి"), ("te", "Priyathama", "ప్రియతమా"),
        ("te", "Hoyna Hoyna", "హొయ్నా హొయ్నా"), ("te", "Kanulanu Thaake", "కనులను తాకే"),
        ("te", "Nuvvunte Naa Jathagaa", "నువ్వుంటే నా జతగా"), ("te", "Emo Emo", "ఏమో ఏమో"), ("te", "Manasa Manasa", "మనసా మనసా"),
        ("te", "Pillaa Raa", "పిల్లా రా"), ("te", "Seeti Maar", "సీటీ మార్"), ("te", "Jigelu Rani", "జిగేలు రాణి"),
        ("te", "Rangamma Mangamma", "రంగమ్మ మంగమ్మ"), ("te", "Choosi Chudangane", "చూసి చూడంగానే"), ("te", "Inthandham", "ఇంతందం"),
        ("te", "Jai Balayya", "జై బాలయ్య"), ("te", "Dheevara", "ధీవర"), ("te", "Pranaamam", "ప్రాణామం"),
        ("te", "Kurchi Madathapetti", "కుర్చీ మడతపెట్టి"), ("te", "Chuttamalle", "చుట్టమల్లె"), ("te", "Ye Mantramo", "ఏ మంత్రమో"),
        ("te", "Bujji Thalli", "బుజ్జి తల్లి"), ("te", "Nijame Ne Chebutunna", "నిజమే నే చెబుతున్నా"), ("te", "Hrudayama", "హృదయమా"),
        ("te", "Ee Raathale", "ఈ రాతలే"),
    ];

    /// Spotify's spelling of a title vs the way the recogniser (or the Hindi/Telugu second reading) wrote it. Rules,
    /// not this list, do the work: these are real titles picked to cover each rule, Hindi and Telugu.
    #[test]
    fn any_hindi_or_telugu_title_matches_in_another_spelling() {
        let same = [
            ("Tum Hi Ho", "tum hee ho"),
            ("Kesariya (From \"Brahmastra\")", "kesariyaa"),
            ("Channa Mereya", "channa mereyaa"),
            ("Apna Bana Le", "apna banaa le"),
            ("Kabhi Kabhi Aditi", "kabi kabi aditi"),
            ("Tujhe Kitna Chahne Lage", "tuje kitna chahne lage"),
            ("Dil Diyan Gallan", "dil diyan galan"),
            ("Shayad", "sayad"),
            ("Zinda", "jinda"),
            ("Khairiyat", "kairiyat"),
            ("Phir Bhi Tumko Chaahunga", "fir bhi tumko chahunga"),
            ("Agar Tum Saath Ho", "agar tum sath ho"),
            ("Mann Mera", "man mera"),
            ("Ve Maahi", "ve mahi"),
            ("Jhoome Jo Pathaan", "jhume jo pathan"),
            ("Tere Vaaste", "tere waaste"),
            ("Hawayein", "havayein"),
            ("Bekhayali", "bekayali"),
            ("Raataan Lambiyan", "ratan lambiyan"),
            ("Samajavaragamana", "samaja varagamana"),
            ("Butta Bomma", "buta boma"),
            ("Srivalli", "shrivalli"),
            ("Oo Antava Oo Oo Antava", "oo antava"),
            ("Inkem Inkem Inkem Kaavaale", "inkem inkem inkem kavale"),
            ("Naatu Naatu", "natu natu"),
            ("Kalaavathi", "kalavati"),
            ("Nee Kannu Neeli Samudram", "ni kannu nili samudram"),
            ("Husn by Anuv Jain", "husn by anuv jain"),
        ];
        for (title, heard) in same {
            assert!(play_match_score(title, heard) >= 70, "{title:?} should match {heard:?}");
        }
        let different = [
            ("Husna", "husn"),
            ("Kesariya", "kesari"),
            ("Tum Se Hi", "tum hi ho"),
            ("Case 53: The East Area Rapist", "case area"),
            ("Dilbar", "dil"),
            ("Let Her Go x Husn", "husn"),
        ];
        for (title, heard) in different {
            assert_eq!(play_match_score(title, heard), 0, "{title:?} must not match {heard:?}");
        }
        // The exact spelling still wins over another spelling on the same page.
        let names = vec!["Play Tum Hee Ho".to_string(), "Play Tum Hi Ho".to_string()];
        assert_eq!(best_play_button(&names, "tum hi ho"), Some(1));
    }

    /// What the 100-song measurement found on 2026-12-10, each pinned.
    #[test]
    fn the_song_measurement_findings_stay_fixed() {
        // a song row beats a card of the same name (the card "Tum Hi Ho" was a playlist that started "Gerua")
        let names = vec!["Play Tum Hi Ho".to_string(), "Play Tum Hi Ho by Mithoon, Arijit Singh".to_string()];
        assert_eq!(best_play_button(&names, "tum hi ho"), Some(1));
        // the same title beats a longer title that starts with the words, wherever each is listed
        let names = vec!["Play Tum Hi Ho Bandhu by Neeraj Shridhar".to_string(), "Play Tum Hi Ho".to_string()];
        assert_eq!(best_play_button(&names, "tum hi ho"), Some(1));
        // a starts-with match alone is reported with its lower score (the press waits for the page to settle)
        let names = vec!["Play Tum Hi Ho Bandhu by Neeraj Shridhar".to_string()];
        assert_eq!(best_play_button_scored(&names, "tum hi ho"), Some((0, 70)));
        // -iya / -eya / -ia endings
        for (title, heard) in [("Channa Mereya", "channa meria"), ("Chaleya", "chaliya"), ("Kesariya", "kesaria"), ("Kesariya", "kesariyaa")] {
            assert!(play_match_score(title, heard) >= 86, "{title:?} vs {heard:?}");
        }
        assert_eq!(play_match_score("Husna", "husn"), 0, "the ending rule does not touch Husn/Husna");
        // a pause after "play"
        use crate::intent_parser::{parse_deterministic, ParsedIntent};
        for said in ["Play. Kesariya.", "Play, tum hi ho", "play - channa mereya", "Ple Chutta Mille", "Plea, Muskurane", "Plea. Pranamam."] {
            match parse_deterministic(said).map(|r| r.intent) {
                Some(ParsedIntent::PlayMusic { query: Some(q), .. }) => assert!(!q.starts_with(['.', ',', '-']), "{said}: {q}"),
                other => panic!("{said}: {other:?}"),
            }
        }
        // ... and the noise filter keeps them (it deleted 109 such transcripts), while "please" stays what it is
        assert_eq!(crate::stt::filter_transcript_counted("Ple Chutta Mille Naa Kannule"), "Ple Chutta Mille Naa Kannule");
        assert!(!matches!(
            parse_deterministic("please alima").map(|r| r.intent),
            Some(ParsedIntent::PlayMusic { .. })
        ));
    }

    #[test]
    fn music_goes_to_youtube_only_when_spotify_is_missing() {
        assert!(plays_on_youtube_instead("play", PLAYER_SPOTIFY, false));
        assert!(!plays_on_youtube_instead("play", PLAYER_SPOTIFY, true), "Spotify installed: Spotify");
        assert!(!plays_on_youtube_instead("open", PLAYER_SPOTIFY, false), "'open Spotify' says it is missing");
        assert!(!plays_on_youtube_instead("pause", PLAYER_SPOTIFY, false));
        assert!(!plays_on_youtube_instead("play", PLAYER_APPLE_MUSIC, false));
        use crate::intent_parser::{parse_deterministic, ParsedIntent};
        for said in ["play husn is youtube", "play husn in youtube", "play husn on youtube"] {
            match parse_deterministic(said).map(|r| r.intent) {
                Some(ParsedIntent::PlayMusic { query, player }) => {
                    assert_eq!(query.as_deref(), Some("husn"), "{said}");
                    assert_eq!(player.as_deref(), Some("youtube"), "{said}");
                }
                other => panic!("{said}: {other:?}"),
            }
        }
        // No player named: the default (Spotify), so case 1 applies.
        match parse_deterministic("play kesariya").map(|r| r.intent) {
            Some(ParsedIntent::PlayMusic { player: None, .. }) => {}
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unknown_action_is_refused_without_side_effects() {
        assert!(matches!(plan_windows("rewind", None, PLAYER_SPOTIFY, "Spotify", all_installed), WinPlan::Refuse(ref s) if s.contains("rewind")));
        assert!(matches!(plan_windows("", None, PLAYER_SPOTIFY, "Spotify", all_installed), WinPlan::Refuse(_)));
    }
}
