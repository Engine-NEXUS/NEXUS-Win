//! The laptop itself: volume, brightness, and the facts it knows about itself (time, date, battery, storage, memory,
//! Windows, Wi-Fi). Answered here, never by the chat model: that model has no clock and cannot see this computer, and
//! told the owner "I don't have access to your hardware details" (log 2026-12-20).
//!
//! `parse` reads a sentence `rephrase::norm` already cleaned. A change is reported from what was read back afterwards,
//! never from what was asked for.

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

/// The label these commands travel under. Slots: `ask`, and for a level `how` ("set" | "up" | "down") and `value`.
pub(crate) const LABEL: &str = "system_laptop";

/// One step for "louder" and "brighter".
const STEP: u32 = 10;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("laptop pattern")
}

const SOUND: &str = r"(?:the |my |this )?(?:(?:system|laptop|computer|speaker|pc)(?: is)? )?(?:volume|sound|audio)(?: level)?";
const LIGHT: &str = r"(?:the |my |this )?(?:(?:screen|display|laptop|monitor) )?brightness(?: level)?";
const BY: &str = r"(?: (?:a |some )?(?:little|bit|lot|notch|tad|more)(?: bit)?(?: more)?)?(?: by (\w+)(?: percent)?)?";
const LAPTOP: &str = r"(?:the |my |this )?(?:laptop|computer|pc|system|machine)";

struct Level {
    up: Regex,
    down: Regex,
    set: Regex,
    max: Regex,
    ask: Regex,
}

fn level(noun: &str, up_words: &str, down_words: &str) -> Level {
    Level {
        up: re(&format!(
            r"^(?:(?:turn|crank|bring|put|push) up {noun}{BY}|(?:turn|crank|bring|put|push) {noun} up{BY}|(?:increase|raise|boost) {noun}{BY}|{noun} (?:up|higher){BY}|(?:{up_words}){BY})$"
        )),
        down: re(&format!(
            r"^(?:(?:turn|bring|put) down {noun}{BY}|(?:turn|bring|put) {noun} down{BY}|(?:decrease|lower|reduce|drop|cut) {noun}{BY}|{noun} (?:down|lower){BY}|(?:{down_words}){BY})$"
        )),
        set: re(&format!(
            r"^(?:(?:set|change|turn|put|make|bring|keep|i want|increase|decrease|raise|lower|reduce|drop|cut|boost|(?:turn|bring|put) (?:up|down)) )?{noun} (?:(?:up|down) )?(?:to |at )?(\w+(?: \w+)?)(?: percent)?$"
        )),
        max: re(&format!(
            r"^(?:(?:set|turn|put|make|bring) )?(?:(?:full|max|maximum) {noun}|{noun} (?:up )?(?:to |at )?(?:the )?(?:full|max|maximum|hundred)|{noun} all the way up)$"
        )),
        ask: re(&format!(r"^(?:what is|how (?:loud|high|bright) is|tell me|check|what percent is) {noun}(?: (?:at|set to|now|right now))*$")),
    }
}

static VOLUME: Lazy<Level> = Lazy::new(|| {
    level(
        SOUND,
        &format!(r"(?:make (?:it|{SOUND}) )?(?:a (?:bit|little) )?louder|(?:turn|crank) it up|(?:it|{SOUND}) is too (?:low|quiet|soft)|i (?:cannot|can not) hear (?:it|anything|you)"),
        &format!(r"(?:make (?:it|{SOUND}) )?(?:a (?:bit|little) )?(?:quieter|softer)|turn it down|(?:it|{SOUND}) is too (?:loud|high)"),
    )
});
static BRIGHTNESS: Lazy<Level> = Lazy::new(|| {
    const SCREEN: &str = r"(?:the |my |this )?(?:screen|display|monitor)";
    level(
        LIGHT,
        &format!(r"(?:make (?:it|{SCREEN}) )?(?:a (?:bit|little) )?brighter|brighten (?:up )?{SCREEN}|{SCREEN} is too (?:dark|dim)"),
        &format!(r"(?:make (?:it|{SCREEN}) )?(?:a (?:bit|little) )?(?:dimmer|darker)|dim {SCREEN}|{SCREEN} is too bright"),
    )
});
static MUTE: Lazy<Regex> = Lazy::new(|| re(&format!(r"^(?:mute|silence)(?: (?:{LAPTOP}|{SOUND}|the speakers?|everything|it))?$|^turn off {SOUND}$|^turn {SOUND} off$")));
static UNMUTE: Lazy<Regex> = Lazy::new(|| re(&format!(r"^unmute(?: (?:{LAPTOP}|{SOUND}|the speakers?|everything|it))?$|^turn (?:back )?on {SOUND}$|^turn {SOUND} (?:back )?on$|^turn on {SOUND} again$")));

/// Questions about this computer: the pattern and what is looked up.
static FACTS: Lazy<Vec<(Regex, &str)>> = Lazy::new(|| {
    const ASK: &str = r"(?:what is|tell me|check|show me|say|give me|do you (?:know|have)|what)";
    [
        (format!(r"^(?:{ASK} )?(?:the )?(?:current |exact )?time(?: (?:now|right now|is it|it is|is it now|is it right now|please))?$"), "time"),
        (r"^(?:tell me |do you know )?what time (?:is it|it is)(?: now| right now| here)?$".into(), "time"),
        (format!(r"^(?:{ASK} )?(?:the |today's |todays )?(?:current )?date(?: (?:today|is it|is it today|of today|now))?$"), "date"),
        (r"^(?:tell me )?(?:what|which) (?:day|date) (?:is it|it is|is today|is it today|today is)$".into(), "date"),
        (r"^what (?:is )?(?:the )?day(?: is)? (?:today|it)$".into(), "date"),
        (r"^what is today$".into(), "date"),
        (r"^(?:what|which) month (?:is it|are we in|is this)(?: now)?$".into(), "date"),
        (r"^(?:what|which) year (?:is it|are we in|is this)(?: now)?$".into(), "date"),
        (format!(r"^(?:{ASK} )?(?:the |my |{LAPTOP} )?battery(?: (?:level|percentage|percent|status|life|left|charge))*(?: (?:now|at|of {LAPTOP}))?$"), "battery"),
        (format!(r"^how much (?:battery|charge|power)(?: (?:is|do i have|does {LAPTOP} have))?(?: (?:left|remaining|there))*(?: (?:on|in) {LAPTOP})?$"), "battery"),
        (format!(r"^(?:is|are) (?:{LAPTOP}|the battery|my battery|it|we|i)?\s?(?:charging|charged|plugged in)$"), "battery"),
        (format!(r"^am i (?:charging|plugged in|on battery)$"), "battery"),
        (format!(r"^how much (?:free |disk |hard disk |ssd )*(?:storage|space|disk)(?: space)?(?: (?:is|do i have|does {LAPTOP} have))?(?: (?:left|free|remaining|available|there))*(?: (?:on|in) {LAPTOP})?$"), "storage"),
        (format!(r"^(?:{ASK} )?(?:the |my )?(?:free |disk |hard disk )*(?:storage|disk space|free space)(?: (?:left|status))?$"), "storage"),
        (format!(r"^(?:what is|how fast is|tell me|check) (?:the )?(?:speed|frequency)?(?: of )?(?:the |my )?(?:ram|memory)(?: (?:speed|frequency))?(?: (?:in|of|on) {LAPTOP})?$"), "ram_speed"),
        (format!(r"^how much (?:ram|memory)(?: (?:is|do i have|does {LAPTOP} have|am i using))?(?: (?:left|free|used|being used|in use|there|in total))*(?: (?:in|on) {LAPTOP})?$"), "ram"),
        (r"^(?:what is )?(?:my |the )?(?:ram|memory) usage$".into(), "ram"),
        (format!(r"^(?:what|which) (?:processor|cpu|chip)(?: is (?:in|on)| does| do)? ?(?:i|{LAPTOP})?(?: have| running)?$"), "cpu"),
        (r"^what is (?:my |the )?(?:processor|cpu)$".into(), "cpu"),
        (format!(r"^(?:what|which) (?:graphics card|gpu|graphics)(?: is (?:in|on)| does| do)? ?(?:i|{LAPTOP})?(?: have)?$"), "gpu"),
        (r"^what is (?:my |the )?(?:graphics card|gpu)$".into(), "gpu"),
        (format!(r"^(?:what|which) (?:windows version|version of windows|windows)(?: am i (?:on|using|running)| is this| do i have| is {LAPTOP} (?:on|running))?$"), "windows"),
        (r"^what is my windows version$".into(), "windows"),
        (format!(r"^(?:what|which) (?:wifi|wi-fi|network)(?: network)? (?:am i|is {LAPTOP}|are we) (?:connected to|on|using)$"), "network"),
        (format!(r"^(?:am i|is {LAPTOP}|are we|is (?:the |my )?(?:wifi|wi-fi|internet)) (?:connected|online|working|on)(?: to (?:the |a )?(?:internet|wifi|wi-fi|network))?$"), "network"),
        (r"^do (?:i|we) have (?:an )?(?:internet|wifi|wi-fi)(?: connection)?$".into(), "network"),
        (r"^what is (?:my |the )?(?:local )?ip(?: address)?$".into(), "ip"),
        (format!(r"^how long has (?:{LAPTOP}|it) been (?:on|running|up)$|^(?:what is )?(?:my |the )?(?:system )?uptime$"), "uptime"),
    ]
    .into_iter()
    .map(|(p, what)| (re(&p), what))
    .collect()
});

/// "50", "fifty", "forty five", "half", "zero": a level from 0 to 100.
fn number(text: &str) -> Option<u32> {
    let t = text.trim().trim_end_matches(" percent").trim_end_matches('%').trim();
    if let Ok(n) = t.parse::<u32>() {
        return (n <= 100).then_some(n);
    }
    let word = |w: &str| -> Option<u32> {
        const ONES: [&str; 20] = [
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
            "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
        ];
        const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
        ONES.iter().position(|o| *o == w).or_else(|| TENS.iter().position(|o| *o == w).map(|i| (i + 2) * 10)).and_then(|n| u32::try_from(n).ok())
    };
    match t.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["half"] => Some(50),
        ["hundred"] | ["one", "hundred"] | ["a", "hundred"] => Some(100),
        [w] => word(w),
        [tens, one] => word(tens).filter(|n| *n >= 20).zip(word(one).filter(|n| (1..10).contains(n))).map(|(a, b)| a + b),
        _ => None,
    }
}

fn step(re: &Regex, t: &str) -> Option<u32> {
    let c = re.captures(t)?;
    // a "by <something>" that is no number is not understood, rather than guessed
    match c.iter().skip(1).flatten().next() {
        Some(by) => number(by.as_str()).filter(|n| *n > 0),
        None => Some(STEP),
    }
}

fn parse_level(l: &Level, ask: &str, t: &str) -> Option<Value> {
    if l.max.is_match(t) {
        return Some(json!({ "ask": ask, "how": "set", "value": 100 }));
    }
    if let Some(n) = step(&l.up, t) {
        return Some(json!({ "ask": ask, "how": "up", "value": n }));
    }
    if let Some(n) = step(&l.down, t) {
        return Some(json!({ "ask": ask, "how": "down", "value": n }));
    }
    if let Some(n) = l.set.captures(t).and_then(|c| number(&c[1])) {
        return Some(json!({ "ask": ask, "how": "set", "value": n }));
    }
    l.ask.is_match(t).then(|| json!({ "ask": ask, "how": "read" }))
}

static MINIMIZE: Lazy<Regex> = Lazy::new(|| re(r"^(?:minimize|hide) (?:the |my )?(.+?)(?: window| app)?$"));
static RECYCLE: Lazy<Regex> = Lazy::new(|| re(r"^(?:empty|clear|clean|open|show me) (?:out )?(?:the |my )?(?:recycle bin|trash|bin)$"));

/// The slots of a laptop command, or nothing. `t` comes from `rephrase::norm`. Pure.
pub(crate) fn parse(t: &str) -> Option<Value> {
    if UNMUTE.is_match(t) {
        return Some(json!({ "ask": "mute", "how": "off" }));
    }
    if MUTE.is_match(t) {
        return Some(json!({ "ask": "mute", "how": "on" }));
    }
    if RECYCLE.is_match(t) {
        return Some(json!({ "ask": "recycle" }));
    }
    if let Some(name) = MINIMIZE.captures(t).map(|c| c[1].to_string()).filter(|n| is_window_name(t, n)) {
        return Some(json!({ "ask": "minimize", "app": name }));
    }
    parse_level(&VOLUME, "volume", t)
        .or_else(|| parse_level(&BRIGHTNESS, "brightness", t))
        .or_else(|| FACTS.iter().find(|(p, _)| p.is_match(t)).map(|(_, what)| json!({ "ask": what })))
}

/// "minimize character map" names an app this list need not know; the answer says so when no such window is open.
/// "Hide" is an everyday word, so there it must be a known app.
fn is_window_name(said: &str, name: &str) -> bool {
    const NOT_A_NAME: &[&str] = &[
        "it", "this", "that", "these", "all", "every", "everything", "current", "window", "windows", "screen", "app", "apps", "active", "other", "them", "both", "down", "a", "an", "your", "his", "her",
    ];
    crate::desktop_keys::is_switchable(name)
        || (said.starts_with("minimize ") && !said.starts_with("minimize the ") && name.split(' ').count() <= 3 && name.split(' ').all(|w| !NOT_A_NAME.contains(&w)))
}

/// The level to set: `now` is a percentage. Pure.
fn target(now: u32, how: &str, value: u32) -> u32 {
    match how {
        "up" => (now + value).min(100),
        "down" => now.saturating_sub(value),
        _ => value.min(100),
    }
}

/// What to say after a level was changed: from what was read back. Pure.
fn level_line(name: &str, before: u32, wanted: u32, after: Result<u32, String>) -> String {
    match after {
        Ok(n) if n.abs_diff(wanted) <= 2 => match n {
            _ if before.abs_diff(n) <= 1 && n >= 99 => format!("{name} is already at full, sir."),
            _ if before == 0 && n == 0 => format!("{name} is already at zero, sir."),
            _ => format!("{name} is at {n} percent, sir."),
        },
        Ok(n) => format!("I asked for {wanted} percent, sir, but {} is at {n}.", name.to_lowercase()),
        Err(_) => format!("I couldn't check the {}, sir, so I can't say it changed.", name.to_lowercase()),
    }
}

fn percent(level: f32) -> u32 {
    (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Do it, or look it up, and return what to say. Blocking (up to about two seconds for the few facts Windows is slow with).
pub(crate) fn run(slots: &Value) -> String {
    let ask = slots["ask"].as_str().unwrap_or("");
    let how = slots["how"].as_str().unwrap_or("");
    let value = slots["value"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(STEP);
    let now = chrono::Local::now();
    match ask {
        "volume" => volume(how, value),
        "mute" => mute(how == "on"),
        "brightness" => brightness(how, value),
        "minimize" => minimize(slots["app"].as_str().unwrap_or("")),
        "recycle" => recycle_bin(),
        "time" => format!("It's {}, sir.", now.format("%-I:%M %p")),
        "date" => format!("It's {}, sir.", now.format("%A, %-d %B %Y")),
        "battery" => battery(),
        "storage" => storage(),
        "ram" => ram(),
        "cpu" => cpu(),
        "windows" => sysinfo::System::long_os_version().map_or_else(|| unknown("the Windows version"), |v| format!("This is {v}, sir.")),
        "uptime" => format!("Your laptop has been on for {}, sir.", how_long(sysinfo::System::uptime())),
        "ip" => local_ip().map_or_else(|| "You're not on a network right now, sir.".into(), |ip| format!("Your address on this network is {ip}, sir.")),
        "network" => network(),
        "gpu" => asked_windows("(Get-CimInstance Win32_VideoController).Name").map_or_else(|| unknown("the graphics card"), |g| format!("You have {}, sir.", listed(&spoken_name(&g)))),
        "ram_speed" => asked_windows("(Get-CimInstance Win32_PhysicalMemory).ConfiguredClockSpeed")
            .and_then(|s| s.lines().find_map(|l| l.trim().parse::<u32>().ok()).filter(|n| *n > 0))
            .map_or_else(|| unknown("the memory speed"), |mhz| format!("Your memory runs at {mhz} megahertz, sir.")),
        _ => "I couldn't do that, sir.".into(),
    }
}

/// "Intel(R) Arc(TM) B390 GPU" without the marks a voice would read out.
fn spoken_name(name: &str) -> String {
    ["(R)", "(TM)", "(C)", "\u{ae}", "\u{2122}"].iter().fold(name.to_string(), |n, mark| n.replace(mark, ""))
}

/// "4 days and 4 hours": nobody counts a week in hours.
fn how_long(seconds: u64) -> String {
    let (days, hours) = (seconds / 86_400, seconds % 86_400 / 3_600);
    let of = |n: u64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match (days, hours) {
        (0, _) => crate::watch_runner::human_duration(seconds * 1000),
        (d, 0) => of(d, "day"),
        (d, h) => format!("{} and {}", of(d, "day"), of(h, "hour")),
    }
}

fn unknown(what: &str) -> String {
    format!("Windows didn't tell me {what}, sir.")
}

fn volume(how: &str, value: u32) -> String {
    if how != "read" {
        // NEXUS may still hold the volume it speaks at: give the owner's back first, so that is what gets changed.
        crate::volume::force_restore_volume();
    }
    let Ok(before) = crate::volume::get_system_volume().map(percent) else {
        return "I can't reach the volume right now, sir.".into();
    };
    if how == "read" {
        return format!("The volume is at {before} percent, sir.");
    }
    let wanted = target(before, how, value);
    if let Err(e) = crate::volume::set_system_volume(wanted as f32 / 100.0) {
        tracing::warn!("laptop: {e}");
        return "I couldn't change the volume, sir.".into();
    }
    if wanted > 0 {
        // "Louder" on a muted laptop means: let me hear it.
        let _ = crate::volume::set_system_mute(false);
    }
    level_line("Volume", before, wanted, crate::volume::get_system_volume().map(percent))
}

/// The name an app's window ends with ("... - Google Chrome").
fn window_name(app: &str) -> &str {
    match app {
        "chrome" => "google chrome",
        "edge" => "microsoft edge",
        "firefox" => "mozilla firefox",
        "vs code" => "visual studio code",
        other => other,
    }
}

fn minimize(app: &str) -> String {
    if crate::live::commands::window::minimize_app(window_name(app)) {
        "Minimized, sir.".into()
    } else {
        format!("I don't see an open {app} window, sir.")
    }
}

/// Emptying it cannot be undone, so the folder is opened and the button stays the owner's.
fn recycle_bin() -> String {
    if cfg!(windows) && crate::no_window::command("explorer.exe").arg("shell:RecycleBinFolder").spawn().is_ok() {
        "Here is the recycle bin, sir. Emptying it can't be undone, so that button is yours.".into()
    } else {
        "I couldn't open the recycle bin, sir.".into()
    }
}

fn mute(on: bool) -> String {
    if let Err(e) = crate::volume::set_system_mute(on) {
        tracing::warn!("laptop: {e}");
        return "I couldn't change that, sir.".into();
    }
    match crate::volume::get_system_mute() {
        Ok(now) if now == on => if on { "Muted, sir." } else { "Sound is on, sir." }.into(),
        _ => "I asked Windows for that, sir, but the sound didn't change.".into(),
    }
}

fn brightness(how: &str, value: u32) -> String {
    let Some(before) = panel::read() else {
        return "This screen doesn't let me change its brightness, sir.".into();
    };
    if how == "read" {
        return format!("The brightness is at {before} percent, sir.");
    }
    // zero is a black screen on some laptops: the owner could not find the way back
    let wanted = target(before, how, value).max(5);
    if !panel::write(wanted) {
        return "I couldn't change the brightness, sir.".into();
    }
    // Windows reports the old level for a moment: asked at once, "brightness up" was answered with "it is still at 30"
    // while the screen did get brighter (live run 2026-12-26).
    let mut now = panel::read();
    for _ in 0..12 {
        if now.is_some_and(|n| n.abs_diff(wanted) <= 2) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        now = panel::read();
    }
    level_line("Brightness", before, wanted, now.ok_or_else(String::new))
}

fn battery_line(r: Option<crate::battery_guard::Reading>) -> String {
    match r {
        None => "I can't read a battery here, sir.".into(),
        Some(r) if r.on_ac && r.percent >= 100 => "Your battery is full, sir, and plugged in.".into(),
        Some(r) => format!("Your battery is at {} percent, sir, and {}.", r.percent, if r.on_ac { "plugged in" } else { "not plugged in" }),
    }
}

fn battery() -> String {
    battery_line(crate::battery_guard::read_battery())
}

fn gigabytes(bytes: u64) -> u64 {
    (bytes as f64 / (1024.0 * 1024.0 * 1024.0)).round() as u64
}

fn storage() -> String {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut lines: Vec<String> = disks
        .iter()
        .filter(|d| !d.is_removable() && d.total_space() > 0)
        .map(|d| {
            let name: String = d.mount_point().to_string_lossy().chars().filter(|c| c.is_alphanumeric()).collect();
            format!("{} gigabytes free of {} on {}", gigabytes(d.available_space()), gigabytes(d.total_space()), if name.is_empty() { "the disk".into() } else { name })
        })
        .collect();
    lines.dedup();
    if lines.is_empty() { unknown("the free space") } else { format!("You have {}, sir.", listed(&lines.join("\n"))) }
}

fn ram() -> String {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    if sys.total_memory() == 0 {
        return unknown("the memory");
    }
    format!("You have {} gigabytes of memory, sir, and {} are in use.", gigabytes(sys.total_memory()), gigabytes(sys.used_memory()))
}

fn cpu() -> String {
    let mut sys = sysinfo::System::new();
    sys.refresh_cpu_all();
    match sys.cpus().first().map(|c| c.brand().trim().to_string()).filter(|b| !b.is_empty()) {
        Some(b) => format!("It's {}, sir.", b.replace("(R)", "").replace("(TM)", "")),
        None => unknown("the processor"),
    }
}

fn local_ip() -> Option<std::net::IpAddr> {
    // Nothing is sent: connecting a UDP socket only makes Windows choose the network card it would use.
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:80").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

fn network() -> String {
    if local_ip().is_none() {
        return "You're not connected to a network, sir.".into();
    }
    match asked_windows("(Get-NetConnectionProfile | Where-Object IPv4Connectivity -eq 'Internet').Name") {
        Some(name) => format!("You're online, sir, through {}.", listed(&name)),
        None => "You're on a network, sir, but Windows sees no internet on it.".into(),
    }
}

/// Lines as spoken words: "a, b and c". Pure.
fn listed(text: &str) -> String {
    let mut items: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    items.dedup();
    match items.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// One fixed question to Windows. Only constants of this file are ever passed here, never a word that was spoken.
fn asked_windows(question: &'static str) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let out = crate::no_window::command("powershell").args(["-NoProfile", "-NonInteractive", "-Command", question]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// The brightness of the built-in screen, through the driver every laptop panel has. An external monitor has none.
#[cfg(target_os = "windows")]
mod panel {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ACCESS_FLAGS, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::IO::DeviceIoControl;

    const QUERY: u32 = 0x0023_0498; // IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS
    const SET: u32 = 0x0023_049C; // IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS

    fn open() -> Option<HANDLE> {
        let name: Vec<u16> = r"\\.\LCD".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `name` is a zero-terminated string that outlives the call.
        unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()), FILE_ACCESS_FLAGS(0xC000_0000), FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(),
                OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), HANDLE(0),
            )
        }
        .ok()
    }

    /// Percent, while on battery or on the charger (whichever applies now).
    pub(super) fn read() -> Option<u32> {
        let h = open()?;
        // policy, level on the charger, level on battery
        let mut b = [0u8; 3];
        let mut got = 0u32;
        // SAFETY: `b` is as long as the length passed, and `h` was opened above.
        let ok = unsafe { DeviceIoControl(h, QUERY, std::ptr::null(), 0, b.as_mut_ptr().cast(), 3, &mut got, std::ptr::null_mut()) };
        // SAFETY: closes the handle opened above, once.
        unsafe { CloseHandle(h) };
        if ok.0 == 0 || got < 3 {
            return None;
        }
        let on_ac = crate::battery_guard::read_battery().map_or(true, |r| r.on_ac);
        Some(u32::from(if on_ac { b[1] } else { b[2] }).min(100))
    }

    pub(super) fn write(percent: u32) -> bool {
        let Some(h) = open() else { return false };
        let level = percent.min(100) as u8;
        let b = [3u8, level, level]; // 3 = both, so unplugging does not jump back
        let mut got = 0u32;
        // SAFETY: as in `read`.
        let ok = unsafe { DeviceIoControl(h, SET, b.as_ptr().cast(), 3, std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut()) };
        // SAFETY: closes the handle opened above, once.
        unsafe { CloseHandle(h) };
        ok.0 != 0
    }
}

#[cfg(not(target_os = "windows"))]
mod panel {
    pub(super) fn read() -> Option<u32> {
        None
    }
    pub(super) fn write(_percent: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(said: &str) -> Option<Value> {
        parse(&crate::rephrase::bare(said)) // as `parse_deterministic` asks
    }

    #[test]
    fn a_level_is_read_as_a_step_or_a_number() {
        for (said, ask, how, value) in [
            ("Volume up.", "volume", "up", 10), ("turn the volume down a bit", "volume", "down", 10), ("increase the volume by 25 percent", "volume", "up", 25),
            ("set the volume to fifty", "volume", "set", 50), ("volume 40", "volume", "set", 40), ("volume forty five percent", "volume", "set", 45),
            ("full volume", "volume", "set", 100), ("Louder, please", "volume", "up", 10), ("turn down the volume to 20", "volume", "set", 20),
            ("set brightness to 80%", "brightness", "set", 80), ("dim the screen", "brightness", "down", 10), ("the screen is too dark", "brightness", "up", 10),
        ] {
            assert_eq!(asked(said), Some(json!({ "ask": ask, "how": how, "value": value })), "{said}");
        }
        for said in ["set the volume to purple", "volume 400", "increase the volume by a mile", "the volume of this book is huge", "volume mixer", "brightness of the sun"] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn a_window_is_minimized_by_the_name_of_its_app() {
        assert_eq!(asked("minimize character map"), Some(json!({ "ask": "minimize", "app": "character map" })));
        for said in ["minimize this", "minimize everything", "minimize all windows", "minimize the risk of fire", "hide the truth", "minimize"] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    /// Opens Character Map on the screen for a moment.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn a_real_window_is_minimized() {
        let mut app = std::process::Command::new("charmap.exe").spawn().expect("charmap");
        std::thread::sleep(std::time::Duration::from_secs(2));
        let (first, second) = (minimize("character map"), minimize("character map"));
        let _ = app.kill();
        assert_eq!((first.as_str(), second.as_str()), ("Minimized, sir.", "I don't see an open character map window, sir."));
    }

    #[test]
    fn answers_are_worded_for_the_ear() {
        assert_eq!(spoken_name("Intel(R) Arc(TM) B390 GPU"), "Intel Arc B390 GPU");
        assert_eq!((how_long(100 * 3_600), how_long(24 * 3_600), how_long(49 * 3_600)), ("4 days and 4 hours".into(), "1 day".into(), "2 days and 1 hour".into()));
    }

    #[test]
    fn steps_stay_inside_the_scale() {
        assert_eq!((target(95, "up", 10), target(5, "down", 10), target(30, "set", 70)), (100, 0, 70));
    }

    #[test]
    fn a_change_is_only_claimed_when_it_was_read_back() {
        assert_eq!(level_line("Volume", 40, 50, Ok(50)), "Volume is at 50 percent, sir.");
        assert_eq!(level_line("Volume", 100, 100, Ok(100)), "Volume is already at full, sir.");
        assert_eq!(level_line("Volume", 40, 50, Ok(40)), "I asked for 50 percent, sir, but volume is at 40.");
        assert_eq!(level_line("Volume", 40, 50, Err("gone".into())), "I couldn't check the volume, sir, so I can't say it changed.");
    }

    #[test]
    fn the_battery_answer_says_whether_it_is_plugged_in() {
        let r = |percent, on_ac| Some(crate::battery_guard::Reading { percent, on_ac });
        assert_eq!(battery_line(r(42, false)), "Your battery is at 42 percent, sir, and not plugged in.");
        assert_eq!(battery_line(r(100, true)), "Your battery is full, sir, and plugged in.");
        assert_eq!(battery_line(None), "I can't read a battery here, sir.");
    }

    #[test]
    fn a_list_is_spoken_as_words() {
        assert_eq!(listed("a\n\n b \nc"), "a, b and c");
        assert_eq!(listed("one"), "one");
    }

    /// Every fact on this machine, printed; levels are only read, never changed.
    #[test]
    #[ignore]
    fn show_the_facts_of_this_laptop() {
        for ask in ["time", "date", "battery", "storage", "ram", "ram_speed", "cpu", "gpu", "windows", "network", "uptime"] {
            let t = std::time::Instant::now();
            println!("{ask}: {} ({} ms)", run(&json!({ "ask": ask })), t.elapsed().as_millis());
        }
        for ask in ["volume", "brightness"] {
            println!("{ask}: {}", run(&json!({ "ask": ask, "how": "read" })));
        }
    }
}
