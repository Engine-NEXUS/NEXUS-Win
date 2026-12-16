//! Play the exact song through Spotify's own Web API instead of typing a search into the Spotify window
//! (owner 2026-12-12: "Spotify search"; research 12; measured offline 111/124 right vs 52 with the old matching).
//!
//! The owner registers ONE Spotify developer app (Development Mode needs the owner's Premium, Feb 2026 rules) and
//! pastes its Client ID into Command Hub > API Keys ("Spotify app Client ID"). "Connect Spotify" logs in once in the
//! browser with PKCE (no secret is stored), redirect `http://127.0.0.1:49153/callback` (Spotify refuses
//! "localhost"). After that, "play X":
//!   1. searches Spotify with the heard name (and, when not clearly settled, the Hindi/Telugu re-readings),
//!   2. lets `song_resolve` pick one song, only when it is clearly ahead,
//!   3. tells this PC's Spotify app to play that exact song (`PUT /me/player/play`).
//! Nothing is typed into Spotify and its window is not touched, so there is nothing to steal focus. Whenever any of
//! this is not available (not set up, offline, Spotify app not running as a device) the caller falls back to the old
//! window path. Tokens live in the OS keychain (`auth_vault`), never in settings.json or logs.

use crate::song_resolve::{self, Candidate, Choice, Reading};
use serde_json::Value;
use std::time::Duration;

/// Command Hub > API Keys slot holding the owner's Spotify app Client ID.
pub(crate) const CLIENT_ID_SLOT: &str = "spotify_client";
/// Vault names (separate from the pasted MCP "spotify" token).
const ACCESS: &str = "spotify_web";
const REFRESH: &str = "spotify_web_refresh";
pub(crate) const PORT: u16 = 49153;
pub(crate) const REDIRECT_URI: &str = "http://127.0.0.1:49153/callback";
/// Only what playing needs: see the devices, start a song.
const SCOPES: &str = "user-read-playback-state user-modify-playback-state";
const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";
/// Search returns at most 10 per request in Development Mode (Feb 2026).
const PER_SEARCH: usize = 10;

fn client() -> reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(4)).build().unwrap_or_default()).clone()
}

pub(crate) fn client_id() -> Option<String> {
    crate::auth_vault::get_api_key(CLIENT_ID_SLOT).map(|s| s.trim().to_string()).filter(|s| looks_like_client_id(s))
}

/// A Spotify Client ID is 32 hex characters. Pure.
pub(crate) fn looks_like_client_id(s: &str) -> bool {
    s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn connected() -> bool {
    client_id().is_some() && crate::auth_vault::get_token(REFRESH).is_some()
}

#[derive(serde::Serialize)]
pub(crate) struct Status {
    pub client_id_set: bool,
    pub connected: bool,
    pub redirect_uri: &'static str,
}

#[tauri::command]
pub(crate) fn spotify_web_status() -> Status {
    Status { client_id_set: client_id().is_some(), connected: connected(), redirect_uri: REDIRECT_URI }
}

#[tauri::command]
pub(crate) fn spotify_web_disconnect() {
    crate::auth_vault::clear_token(ACCESS);
    crate::auth_vault::clear_token(REFRESH);
}

/// One-time login in the browser. Returns a speakable line.
#[tauri::command]
pub(crate) async fn spotify_web_connect() -> Result<String, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some(id) = client_id() else {
        return Err("Add your Spotify app's Client ID under API Keys first, sir.".into());
    };
    let (verifier, challenge) = crate::google::oauth::generate_pkce();
    let state = crate::google::oauth::generate_state();
    let url = authorize_url(&id, &challenge, &state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT))
        .await
        .map_err(|e| format!("Couldn't listen for the Spotify login on port {PORT}: {e}"))?;
    let _ = open::that(&url);
    let deadline = tokio::time::sleep(Duration::from_secs(180));
    tokio::pin!(deadline);
    let code = loop {
        tokio::select! {
            got = listener.accept() => {
                let Ok((mut stream, _)) = got else { continue };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let result = crate::google::oauth::parse_oauth_callback(&req, &state);
                use crate::google::oauth::CallbackResult as R;
                let (status, body) = match &result {
                    R::Success(_) => ("200 OK", "Spotify is connected to NEXUS. You can close this tab."),
                    R::Ignore => ("404 Not Found", ""),
                    R::Error(_) => ("400 Bad Request", "Spotify login failed. Return to NEXUS."),
                };
                let page = format!("<html><body style='font-family:sans-serif;text-align:center;padding-top:50px'><h2>{body}</h2></body></html>");
                let _ = stream
                    .write_all(format!("HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes())
                    .await;
                match result {
                    R::Success(c) => break c,
                    R::Ignore => continue,
                    R::Error(e) => {
                        // The shared parser words a refusal for Google; say it for Spotify.
                        return Err(if e.contains("cancelled") { "The Spotify login was cancelled, sir.".into() } else { "The Spotify login failed, sir.".into() });
                    }
                }
            }
            _ = &mut deadline => return Err("The Spotify login timed out, sir.".into()),
        }
    };
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", REDIRECT_URI),
        ("client_id", id.as_str()),
        ("code_verifier", verifier.as_str()),
    ];
    let body = post_token(ACCOUNTS, &form).await?;
    store_tokens(&body)?;
    Ok("Spotify is connected, sir.".into())
}

/// The browser address for the login. Pure.
pub(crate) fn authorize_url(client_id: &str, challenge: &str, state: &str) -> String {
    let e = |s: &str| crate::media_player::encode_component(s);
    format!(
        "{ACCOUNTS}/authorize?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge_method=S256&code_challenge={}&state={}",
        e(client_id),
        e(REDIRECT_URI),
        e(SCOPES),
        e(challenge),
        e(state)
    )
}

async fn post_token(accounts: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    let r = client()
        .post(format!("{accounts}/api/token"))
        .form(form)
        .send()
        .await
        .map_err(|e| format!("Spotify login service unreachable: {e}"))?;
    let status = r.status();
    let body: Value = r.json().await.map_err(|_| "Spotify login answer unreadable".to_string())?;
    if !status.is_success() {
        let why = body.get("error").and_then(Value::as_str).unwrap_or("error");
        return Err(format!("Spotify refused the login ({why})"));
    }
    Ok(body)
}

/// Keep the access token (minus a minute) and the refresh token Spotify may rotate.
fn store_tokens(body: &Value) -> Result<String, String> {
    let (access, expires, refresh) = parse_token(body).ok_or("Spotify login answer had no token")?;
    crate::auth_vault::set_token(ACCESS, &access, (expires - 60.0).max(30.0));
    if let Some(r) = refresh {
        // No expiry of its own: kept for ten years, dropped when Spotify refuses it.
        crate::auth_vault::set_token(REFRESH, &r, 10.0 * 365.0 * 86400.0);
    }
    Ok(access)
}

/// (access token, seconds valid, new refresh token if any). Pure.
pub(crate) fn parse_token(body: &Value) -> Option<(String, f64, Option<String>)> {
    let access = body.get("access_token")?.as_str()?.to_string();
    let expires = body.get("expires_in").and_then(Value::as_f64).unwrap_or(3600.0);
    let refresh = body.get("refresh_token").and_then(Value::as_str).map(str::to_string);
    Some((access, expires, refresh))
}

async fn access_token(accounts: &str) -> Result<String, String> {
    if let Some(t) = crate::auth_vault::get_token(ACCESS) {
        return Ok(t);
    }
    let id = client_id().ok_or("not set up")?;
    let refresh = crate::auth_vault::get_token(REFRESH).ok_or("not connected")?;
    match post_token(accounts, &[("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("client_id", id.as_str())]).await {
        Ok(body) => store_tokens(&body),
        Err(e) => {
            if e.contains("invalid_grant") {
                // Revoked or expired: say "not connected" from now on instead of failing every play.
                crate::auth_vault::clear_token(REFRESH);
            }
            Err(e)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
}

/// The tracks of one search answer, in Spotify's order. Pure.
pub(crate) fn parse_tracks(body: &Value) -> Vec<Track> {
    body.pointer("/tracks/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|t| {
                    let uri = t.get("uri")?.as_str()?;
                    if !uri.starts_with("spotify:track:") {
                        return None;
                    }
                    let artists = t
                        .get("artists")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| x.get("name").and_then(Value::as_str)).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default();
                    Some(Track { uri: uri.to_string(), name: t.get("name")?.as_str()?.to_string(), artists })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn search(api: &str, token: &str, q: &str) -> Result<Vec<Track>, String> {
    let url = format!("{api}/search?type=track&limit={PER_SEARCH}&market=from_token&q={}", crate::media_player::encode_component(q));
    let r = client().get(url).bearer_auth(token).send().await.map_err(|e| format!("Spotify search unreachable: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("Spotify search answered {}", r.status().as_u16()));
    }
    let body: Value = r.json().await.map_err(|_| "Spotify search answer unreadable".to_string())?;
    Ok(parse_tracks(&body))
}

/// Which device plays: the one already active, else this PC's Spotify app, else any computer. Pure.
pub(crate) fn pick_device(body: &Value, this_pc: &str) -> Option<String> {
    let list = body.get("devices")?.as_array()?;
    let id = |d: &Value| d.get("id").and_then(Value::as_str).map(str::to_string);
    let restricted = |d: &Value| d.get("is_restricted").and_then(Value::as_bool).unwrap_or(false);
    let usable: Vec<&Value> = list.iter().filter(|d| !restricted(d) && id(d).is_some()).collect();
    let is_computer = |d: &Value| d.get("type").and_then(Value::as_str).is_some_and(|t| t.eq_ignore_ascii_case("computer"));
    let name_is_pc = |d: &Value| !this_pc.is_empty() && d.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(this_pc));
    usable
        .iter()
        .find(|d| d.get("is_active").and_then(Value::as_bool).unwrap_or(false) && is_computer(d))
        .or_else(|| usable.iter().find(|d| is_computer(d) && name_is_pc(d)))
        .or_else(|| usable.iter().find(|d| is_computer(d)))
        .and_then(|d| id(d))
}

fn this_pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

async fn play_uri(api: &str, token: &str, uri: &str) -> Result<(), String> {
    let r = client().get(format!("{api}/me/player/devices")).bearer_auth(token).send().await.map_err(|e| format!("Spotify unreachable: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("Spotify devices answered {}", r.status().as_u16()));
    }
    let devices: Value = r.json().await.map_err(|_| "Spotify devices unreadable".to_string())?;
    let device = pick_device(&devices, &this_pc_name()).ok_or("no Spotify app is running on this PC")?;
    let r = client()
        .put(format!("{api}/me/player/play?device_id={}", crate::media_player::encode_component(&device)))
        .bearer_auth(token)
        .json(&serde_json::json!({ "uris": [uri] }))
        .send()
        .await
        .map_err(|e| format!("Spotify unreachable: {e}"))?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err(format!("Spotify refused to play ({})", r.status().as_u16()))
    }
}

/// "tum hi ho by arijit singh" -> ("tum hi ho", Some("arijit singh")). Pure.
pub(crate) fn split_artist(query: &str) -> (String, Option<String>) {
    let q = query.trim();
    match q.to_lowercase().rfind(" by ") {
        Some(i) if i > 0 => (q[..i].trim().to_string(), Some(q[i + 4..].trim().to_string()).filter(|a| !a.is_empty())),
        _ => (q.to_string(), None),
    }
}

/// Every search answer pooled into candidates (same song once). Spotify's own order is the prior: the first hit
/// of a search counts as most popular (Development Mode no longer returns popularity). With an artist named, only
/// that artist's songs stay when there are any. Pure.
pub(crate) fn candidates(results: &[Vec<Track>], artist: Option<&str>) -> (Vec<Candidate>, Vec<Track>) {
    let mut tracks: Vec<Track> = Vec::new();
    let mut pop: Vec<f32> = Vec::new();
    for list in results {
        for (pos, t) in list.iter().enumerate() {
            let p = 1.0 - pos as f32 / PER_SEARCH as f32;
            match tracks.iter().position(|x| x.uri == t.uri) {
                Some(i) => pop[i] = pop[i].max(p),
                None => {
                    tracks.push(t.clone());
                    pop.push(p);
                }
            }
        }
    }
    if let Some(a) = artist.map(|a| a.to_lowercase()) {
        let keep: Vec<bool> = tracks.iter().map(|t| t.artists.to_lowercase().split(", ").any(|n| n.contains(&a) || a.contains(n))).collect();
        if keep.iter().any(|k| *k) {
            let (mut t2, mut p2) = (Vec::new(), Vec::new());
            for ((t, p), k) in tracks.into_iter().zip(pop).zip(keep) {
                if k {
                    t2.push(t);
                    p2.push(p);
                }
            }
            tracks = t2;
            pop = p2;
        }
    }
    let known = crate::vocabulary::names();
    let cands = tracks
        .iter()
        .zip(&pop)
        .map(|(t, p)| Candidate {
            title: t.name.clone(),
            artist: t.artists.clone(),
            popularity: *p,
            known: known.iter().any(|n| n.eq_ignore_ascii_case(&song_resolve::base_title(&t.name))),
        })
        .collect();
    (cands, tracks)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    /// Playing this song now.
    Played { title: String, artists: String },
    /// Close songs; nothing played.
    Unsure(Vec<String>),
    /// Nothing close on Spotify.
    NotFound,
    /// Not set up, offline, no device, cancelled...: use the old way.
    Unavailable(String),
}

/// Search with the first reading; if that is not clearly one song, add the extra readings (fetched only then: they
/// cost a second or two) and decide again. Plays only a clear pick.
pub(crate) async fn find_and_play<F, Fut>(query: &str, extra_readings: F, cancelled: impl Fn() -> bool) -> Outcome
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Vec<String>>,
{
    find_and_play_at(API, ACCOUNTS, query, extra_readings, cancelled).await
}

pub(crate) async fn find_and_play_at<F, Fut>(api: &str, accounts: &str, query: &str, extra_readings: F, cancelled: impl Fn() -> bool) -> Outcome
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Vec<String>>,
{
    let token = match access_token(accounts).await {
        Ok(t) => t,
        Err(e) => return Outcome::Unavailable(e),
    };
    let (name, artist) = split_artist(query);
    let mut readings = vec![Reading { text: name.clone(), weight: 1.0 }];
    let first = match search(api, &token, query).await {
        Ok(t) => t,
        Err(e) => return Outcome::Unavailable(e),
    };
    let mut results = vec![first];
    let (mut cands, mut tracks) = candidates(&results, artist.as_deref());
    let mut choice = song_resolve::resolve(&readings, &cands);
    tracing::info!("spotify_web: '{query}' first pass {} songs -> {choice:?}", cands.len());
    if !matches!(choice, Choice::Pick { .. }) {
        let extra: Vec<String> = extra_readings().await.into_iter().filter(|r| !r.trim().eq_ignore_ascii_case(name.trim())).collect();
        if !extra.is_empty() {
            let q2: Vec<String> = extra.iter().map(|r| match &artist { Some(a) => format!("{r} {a}"), None => r.clone() }).collect();
            let more = futures_util::future::join_all(q2.iter().map(|q| search(api, &token, q))).await;
            results.extend(more.into_iter().filter_map(Result::ok));
            readings.extend(extra.into_iter().map(|t| Reading { text: t, weight: 1.0 }));
            (cands, tracks) = candidates(&results, artist.as_deref());
            choice = song_resolve::resolve(&readings, &cands);
            tracing::info!("spotify_web: with {} readings {} songs -> {choice:?}", readings.len(), cands.len());
        }
    }
    match choice {
        Choice::Pick { index, .. } => {
            if cancelled() {
                return Outcome::Unavailable("cancelled".into());
            }
            let t = &tracks[index];
            match play_uri(api, &token, &t.uri).await {
                Ok(()) => Outcome::Played { title: t.name.clone(), artists: t.artists.clone() },
                Err(e) => Outcome::Unavailable(e),
            }
        }
        Choice::Unsure { best } => {
            let mut names: Vec<String> = Vec::new();
            for i in best {
                let n = format!("{} by {}", song_resolve::base_title(&cands[i].title), cands[i].artist.split(", ").next().unwrap_or(""));
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            Outcome::Unsure(names)
        }
        Choice::Nothing => Outcome::NotFound,
    }
}

/// The spoken question for close songs. Pure.
pub(crate) fn unsure_line(names: &[String]) -> String {
    match names {
        [] => "I'm not sure which song you mean, sir.".into(),
        [one] => format!("Did you mean {one}, sir? Say it again with the singer's name and I'll play it."),
        [a, rest @ ..] => format!("Did you mean {a} or {}, sir? Say it again with the singer's name.", rest.join(" or ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The vault is shared: tests that sign in one at a time.
    static VAULT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn track(uri: &str, name: &str, artist: &str) -> Value {
        json!({ "uri": uri, "name": name, "artists": [{ "name": artist }] })
    }

    #[test]
    fn a_client_id_is_32_hex_characters() {
        assert!(looks_like_client_id("0123456789abcdef0123456789ABCDEF"));
        assert!(!looks_like_client_id("0123456789abcdef"));
        assert!(!looks_like_client_id("0123456789abcdef0123456789abcdeg"));
    }

    #[test]
    fn the_login_address_asks_only_for_playing() {
        let u = authorize_url("abc", "CH", "ST");
        assert!(u.starts_with("https://accounts.spotify.com/authorize?client_id=abc&response_type=code"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A49153%2Fcallback"));
        assert!(u.contains("scope=user-read-playback-state%20user-modify-playback-state"));
        assert!(u.contains("code_challenge_method=S256&code_challenge=CH&state=ST"));
        assert!(!u.contains("localhost"));
    }

    #[test]
    fn tracks_are_read_in_order_and_non_tracks_dropped() {
        let body = json!({ "tracks": { "items": [track("spotify:track:1", "Tum Hi Ho", "Arijit Singh"), track("spotify:episode:2", "Talk", "X"), { "name": "no uri" }] } });
        assert_eq!(parse_tracks(&body), vec![Track { uri: "spotify:track:1".into(), name: "Tum Hi Ho".into(), artists: "Arijit Singh".into() }]);
        assert!(parse_tracks(&json!({})).is_empty());
    }

    #[test]
    fn the_active_computer_then_this_pc_then_any_computer_plays() {
        let d = |id: &str, ty: &str, name: &str, active: bool| json!({ "id": id, "type": ty, "name": name, "is_active": active, "is_restricted": false });
        let body = json!({ "devices": [d("phone", "Smartphone", "Phone", true), d("other", "Computer", "OTHER-PC", false), d("me", "Computer", "MY-PC", false)] });
        assert_eq!(pick_device(&body, "my-pc").as_deref(), Some("me"));
        assert_eq!(pick_device(&body, "").as_deref(), Some("other"));
        let body = json!({ "devices": [d("me", "Computer", "MY-PC", false), d("act", "Computer", "OTHER-PC", true)] });
        assert_eq!(pick_device(&body, "MY-PC").as_deref(), Some("act"));
        // a phone alone never plays: the owner asked this PC
        assert_eq!(pick_device(&json!({ "devices": [d("phone", "Smartphone", "Phone", true)] }), "MY-PC"), None);
        let restricted = json!({ "devices": [{ "id": "r", "type": "Computer", "name": "MY-PC", "is_restricted": true }] });
        assert_eq!(pick_device(&restricted, "MY-PC"), None);
    }

    #[test]
    fn the_singer_is_split_from_the_title() {
        assert_eq!(split_artist("tum hi ho by arijit singh"), ("tum hi ho".into(), Some("arijit singh".into())));
        assert_eq!(split_artist("kesariya"), ("kesariya".into(), None));
        assert_eq!(split_artist("by the way"), ("by the way".into(), None));
    }

    #[test]
    fn a_named_singer_keeps_only_their_songs() {
        let t = |u: &str, n: &str, a: &str| Track { uri: u.into(), name: n.into(), artists: a.into() };
        let r = vec![vec![t("1", "Tum Hi Ho", "Arijit Singh"), t("2", "Tum Hi Ho", "Cover Band")], vec![t("1", "Tum Hi Ho", "Arijit Singh")]];
        let (c, tr) = candidates(&r, Some("arijit"));
        assert_eq!(tr.len(), 1);
        assert_eq!(c[0].popularity, 1.0);
        let (c, _) = candidates(&r, Some("nobody"));
        assert_eq!(c.len(), 2, "an unknown singer filters nothing");
    }

    #[test]
    fn the_question_names_the_close_songs() {
        assert!(unsure_line(&["Pal by Arijit".into(), "Pal Pal by Talwiinder".into()]).starts_with("Did you mean Pal by Arijit or Pal Pal by Talwiinder"));
        assert!(unsure_line(&[]).contains("not sure"));
    }

    /// Two songs that the request names equally well: the extra readings are tried, then it asks and plays nothing.
    #[tokio::test]
    async fn close_songs_are_asked_about_and_never_played() {
        let _one = VAULT.lock().await;
        let (base, reqs, stop) = crate::memcore::test_http::start_mock_server(|req: &str| {
            let first = req.lines().next().unwrap_or("");
            let body = if first.starts_with("GET /search") {
                json!({ "tracks": { "items": [track("spotify:track:a", "Tere Bina", "A. R. Rahman"), track("spotify:track:b", "Tere Liye", "Atif Aslam")] } })
            } else {
                json!({ "devices": [{ "id": "pc", "type": "Computer", "name": "X" }] })
            };
            (200, vec![("Content-Type", "application/json".into())], body.to_string())
        });
        crate::auth_vault::set_api_key(CLIENT_ID_SLOT, "0123456789abcdef0123456789abcdef");
        crate::auth_vault::set_token(ACCESS, "AT", 3600.0);
        crate::auth_vault::set_token(REFRESH, "RT", 3600.0);
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let a2 = asked.clone();
        let got = find_and_play_at(&base, &base, "tere", move || async move { a2.store(true, std::sync::atomic::Ordering::SeqCst); vec!["teray".to_string()] }, || false).await;
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let reqs = reqs.lock().unwrap().join("
");
        crate::auth_vault::clear_token(ACCESS);
        crate::auth_vault::clear_token(REFRESH);
        crate::auth_vault::clear_api_key(CLIENT_ID_SLOT);
        assert!(matches!(got, Outcome::Unsure(ref n) if n.len() == 2), "{got:?}");
        assert!(asked.load(std::sync::atomic::Ordering::SeqCst), "the extra readings were tried before asking");
        assert!(!reqs.contains("PUT /me/player/play"), "nothing is played on a guess");
    }

    /// The whole path against a stand-in Spotify: refresh the token, search, pick, find this PC, play.
    #[tokio::test]
    async fn a_clear_song_is_searched_picked_and_played_on_this_pc() {
        let _one = VAULT.lock().await;
        let (base, reqs, stop) = crate::memcore::test_http::start_mock_server(|req: &str| {
            let first = req.lines().next().unwrap_or("");
            let body = if first.starts_with("POST /api/token") {
                json!({ "access_token": "AT", "expires_in": 3600 })
            } else if first.starts_with("GET /search") {
                json!({ "tracks": { "items": [track("spotify:track:k1", "Kesariya (From \"Brahmastra\")", "Arijit Singh"), track("spotify:track:k2", "Kesari", "Someone")] } })
            } else if first.starts_with("GET /me/player/devices") {
                json!({ "devices": [{ "id": "pc", "type": "Computer", "name": "X", "is_active": false }] })
            } else if first.starts_with("PUT /me/player/play") {
                return (204, vec![], String::new());
            } else {
                return (404, vec![], "{}".into());
            };
            (200, vec![("Content-Type", "application/json".into())], body.to_string())
        });
        crate::auth_vault::set_api_key(CLIENT_ID_SLOT, "0123456789abcdef0123456789abcdef");
        crate::auth_vault::clear_token(ACCESS);
        crate::auth_vault::set_token(REFRESH, "RT", 3600.0);
        let got = find_and_play_at(&base, &base, "kesariya", || async { Vec::new() }, || false).await;
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(got, Outcome::Played { title: "Kesariya (From \"Brahmastra\")".into(), artists: "Arijit Singh".into() });
        let reqs = reqs.lock().unwrap().join("\n");
        assert!(reqs.contains("grant_type=refresh_token"), "token refreshed");
        assert!(reqs.contains("Authorization: Bearer AT") || reqs.to_lowercase().contains("authorization: bearer at"));
        assert!(reqs.contains("PUT /me/player/play?device_id=pc"));
        assert!(reqs.contains("\"uris\":[\"spotify:track:k1\"]"));
        crate::auth_vault::clear_token(ACCESS);
        crate::auth_vault::clear_token(REFRESH);
        crate::auth_vault::clear_api_key(CLIENT_ID_SLOT);
    }
}
