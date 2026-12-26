//! What "Set up my phone" turns on: the rows the person sees, the commands behind each, and how the
//! phone says what came of them. A command's exit code proves nothing, so the phone's app is asked
//! afterwards what it has (`content call … --method access`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::features::helper::Network;

/// The two services of the full app, which has them under these names for good.
const LISTENER: &str = "dev.orither/dev.orither.feature.whatsapp.WhatsAppListener";
const CONTROL: &str = "dev.orither/dev.orither.feature.control.ControlService";
/// Android versions, by what they brought.
const R: u32 = 30;
const S: u32 = 31;
const TIRAMISU: u32 = 33;
/// What Orither's own notifications take.
const NOTICES: &str = "permission:android.permission.POST_NOTIFICATIONS";
/// What finding this computer over Bluetooth takes.
const BLUETOOTH: &str = "permission:android.permission.BLUETOOTH_CONNECT";
/// What Orither's helper takes to come back by itself after a restart. Only adb can give it.
const SECURE: &str = "permission:android.permission.WRITE_SECURE_SETTINGS";

/// A row of the list, by the id the screen knows it by.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    App,
    Link,
    People,
    Media,
    Screen,
    Control,
    Sound,
    Background,
}

impl Part {
    pub const ALL: [Self; 8] = [Self::App, Self::Link, Self::People, Self::Media, Self::Screen, Self::Control, Self::Sound, Self::Background];

    /// What it stands for on the phone, by the ids of its `access` feature.
    pub fn things(self) -> &'static [&'static str] {
        match self {
            Self::App | Self::Link => &[],
            Self::People => &["notifications", "whatsapp", "messages", "calls", "contacts"],
            Self::Media => &["photos", "files"],
            Self::Screen => &["screen", "apps", "app-windows", "handoff"],
            Self::Control => &["touch", "typing"],
            Self::Sound => &["clipboard", "microphone", "speaker", "camera"],
            Self::Background => &["background", "restarts"],
        }
    }

    /// Whether the person may leave it out.
    pub fn optional(self) -> bool {
        !self.things().is_empty()
    }

    /// Whether it takes Orither's switch in the phone's Accessibility settings.
    fn accessibility(self) -> bool {
        matches!(self, Self::Screen | Self::Control | Self::Sound)
    }

    fn title(self) -> &'static str {
        match self {
            Self::App => "Install Orither on the phone",
            Self::Link => "Link it to this computer",
            Self::People => "Notifications, texts, calls and contacts",
            Self::Media => "Photos and files",
            Self::Screen => "See the phone’s screen and open its apps here",
            Self::Control => "Control the phone with this computer’s mouse and keyboard",
            Self::Sound => "Clipboard, microphone, speaker and camera",
            Self::Background => "Stay connected, also after the phone restarts",
        }
    }
}

/// How far a row is.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Progress {
    Will,
    Now,
    On,
    Partly,
    Asks,
    Failed,
    Skipped,
    TurnedOff,
}

/// A row as the screen shows it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Row {
    pub id: Part,
    pub title: String,
    pub detail: Option<String>,
    pub optional: bool,
    pub state: Progress,
    pub note: Option<String>,
}

/// What the phone's app says of itself (`access/list`, with `granted` beside it).
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Access {
    items: Vec<Item>,
    #[serde(default)]
    granted: HashSet<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Item {
    id: String,
    state: String,
    #[serde(default)]
    missing: Vec<String>,
}

impl Item {
    fn lacks(&self, need: &str) -> bool {
        self.state == "off" && self.missing.iter().any(|one| one == need)
    }
}

impl Access {
    pub fn has(&self, need: &str) -> bool {
        self.granted.contains(need)
    }

    fn item(&self, thing: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == thing)
    }

    /// Whether the person turned `thing` off on the phone.
    fn turned_off(&self, thing: &str) -> bool {
        self.item(thing).is_some_and(|item| item.missing.iter().any(|need| need == "turned-off"))
    }

    /// Whether `thing` works, or can never work on this phone and so is not missed.
    fn works(&self, thing: &str) -> bool {
        self.item(thing).is_none_or(|item| item.state != "off")
    }

    /// Whether `thing` is off, and not because the person turned it off.
    fn is_missed(&self, thing: &str) -> bool {
        !self.works(thing) && !self.turned_off(thing)
    }
}

/// Something to turn on, with adb's shell.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub command: String,
    /// What the phone calls it once it is on. None where no app can read it.
    pub need: Option<String>,
    /// The rows it is for: it is left out if none of them is wanted.
    pub parts: &'static [Part],
}

/// Everything there is to turn on for the rows in `wanted`, in order: what the phone needs to say
/// who linked it and to keep the link comes first, since linking follows.
pub fn grants(sdk: u32, xiaomi: bool, wanted: &[Part]) -> Vec<Grant> {
    use Part::{Background, Control, Link, Media, People, Screen, Sound};
    let mut all = Vec::new();
    let mut grant = |parts, need: Option<&str>, command: String| all.push(Grant { command, need: need.map(str::to_owned), parts });
    let permission = |name: &str| (format!("permission:android.permission.{name}"), format!("pm grant dev.orither android.permission.{name}"));

    if sdk >= TIRAMISU {
        let (_, command) = permission("POST_NOTIFICATIONS");
        grant(&[Link], Some(NOTICES), command);
        // Android keeps the next two from apps installed from a file. One that adb installed over such
        // an app still counts as one.
        grant(&[People, Screen, Control, Sound], None, "appops set dev.orither ACCESS_RESTRICTED_SETTINGS allow".into());
    }
    grant(&[Screen, Control, Sound], Some("accessibility"), accessibility());
    grant(&[People], Some("notification-access"), format!("cmd notification allow_listener {LISTENER}"));
    for name in ["READ_CONTACTS", "READ_PHONE_STATE", "READ_CALL_LOG", "CALL_PHONE", "ANSWER_PHONE_CALLS"] {
        let (need, command) = permission(name);
        grant(&[People], Some(&need), command);
    }
    let media: &[&str] = match sdk {
        TIRAMISU.. => &["READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO"],
        R.. => &["READ_EXTERNAL_STORAGE"],
        _ => &["READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE"],
    };
    for name in media {
        let (need, command) = permission(name);
        grant(&[Media], Some(&need), command);
    }
    if sdk >= R {
        grant(&[Media], Some("all-files"), "appops set --uid dev.orither MANAGE_EXTERNAL_STORAGE allow".into());
    }
    grant(&[Screen], Some("project-media"), "appops set dev.orither PROJECT_MEDIA allow".into());
    // Both work through the helper too, which is not there on every phone after a restart.
    for name in ["CAMERA", "RECORD_AUDIO"] {
        let (need, command) = permission(name);
        grant(&[Sound], Some(&need), command);
    }
    grant(&[Background], Some("battery"), "cmd deviceidle whitelist +dev.orither".into());
    if sdk >= S {
        let (need, command) = permission("BLUETOOTH_CONNECT");
        grant(&[Background], Some(&need), command);
    }
    let (need, command) = permission("WRITE_SECURE_SETTINGS");
    grant(&[Background], Some(&need), command);
    if xiaomi {
        // Xiaomi's own switches, by their numbers. Whether its shell may set them is not known: no
        // report of it was found. Other makers' phones know no such numbers.
        grant(&[Background], Some("autostart"), "appops set dev.orither 10008 allow".into());
        grant(&[Screen, Control, Sound], Some("background-windows"), "appops set dev.orither 10021 allow".into());
    }
    all.retain(|grant| grant.parts.iter().any(|part| wanted.contains(part)));
    all
}

/// Turns Orither's accessibility service on beside those of other apps, which stay on.
fn accessibility() -> String {
    format!(
        "old=$(settings get secure enabled_accessibility_services); \
         case \"$old\" in null|'') new={CONTROL} ;; *{CONTROL}*) new=$old ;; *) new=$old:{CONTROL} ;; esac; \
         settings put secure enabled_accessibility_services \"$new\" && settings put secure accessibility_enabled 1"
    )
}

/// What an unticked row turns off on the phone, since its helper could do it anyway: only what this
/// setup would have turned on, never something in use, also where the rest of its row is off. A phone
/// without the app says nothing.
pub fn to_turn_off(before: Option<&Access>, skipped: &[Part]) -> Vec<&'static str> {
    skipped.iter().flat_map(|part| part.things()).copied().filter(|thing| before.is_none_or(|access| access.is_missed(thing))).collect()
}

/// Where a row stands before the person pressed anything.
fn before_the_button(part: Part, access: Option<&Access>) -> Progress {
    let (Some(access), things) = (access, part.things()) else { return Progress::Will };
    if things.is_empty() {
        Progress::Will
    } else if things.iter().all(|thing| access.turned_off(thing)) {
        Progress::TurnedOff
    } else if things.iter().any(|thing| access.is_missed(thing)) {
        Progress::Will
    } else {
        Progress::On
    }
}

/// What of a row is off where the rest of it works, as after an update or once the person refused it:
/// the row turns that on, so it has to say so.
fn off_now(part: Part, access: Option<&Access>) -> Option<String> {
    let access = access?;
    let (missed, others): (Vec<&str>, Vec<&str>) = part.things().iter().copied().partition(|thing| access.is_missed(thing));
    let works = others.iter().any(|thing| !access.turned_off(thing));
    (works && !missed.is_empty()).then(|| format!("Off now: {}.", missed.into_iter().map(name).collect::<Vec<_>>().join(", ")))
}

/// What a thing is called in the middle of a sentence.
fn name(thing: &str) -> &str {
    match thing {
        "whatsapp" => "WhatsApp chats",
        "messages" => "text messages",
        "screen" => "the phone’s screen",
        "apps" => "opening apps on the phone",
        "app-windows" => "the phone’s apps here",
        "handoff" => "sending apps to this computer",
        "background" => "staying connected",
        "restarts" => "coming back after a restart",
        other => other,
    }
}

/// What the list says before the button, from what the phone's app says, if it has the app.
pub struct Before<'a> {
    pub sdk: u32,
    pub app: App,
    pub linked: bool,
    pub access: Option<&'a Access>,
    pub skip: &'a [Part],
}

/// The app that is on the phone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum App {
    #[default]
    Missing,
    Older,
    /// The smaller app, which has no part in what the cable turns on.
    Basic,
    Ready,
}

pub fn rows(before: &Before) -> Vec<Row> {
    Part::ALL
        .into_iter()
        .map(|part| {
            let state = match part {
                Part::App if before.app == App::Ready => Progress::On,
                Part::Link if before.linked => Progress::On,
                _ => before_the_button(part, before.access),
            };
            let (title, detail) = words(part, before);
            let open = part.optional() && state == Progress::Will;
            Row {
                id: part,
                title,
                detail,
                optional: open,
                state: if open && before.skip.contains(&part) { Progress::Skipped } else { state },
                note: match state {
                    Progress::On if part.optional() => Some("On. You can change this on the phone.".into()),
                    Progress::TurnedOff => Some("Turned off on the phone.".into()),
                    _ => off_now(part, before.access),
                },
            }
        })
        .collect()
}

fn words(part: Part, before: &Before) -> (String, Option<String>) {
    match (part, before.app) {
        (Part::App, App::Older) => return ("Bring Orither on the phone up to date".into(), None),
        (Part::App, App::Basic) => {
            let detail = "Replaces the smaller app you downloaded with the full one. Your links and settings stay.";
            return ("Replace the smaller Orither app with the full one".into(), Some(detail.into()));
        }
        _ => {}
    }
    // Android 10 has no way for the helper to come back without the cable.
    if part == Part::Background && before.sdk < R {
        return ("Stay connected in the background".into(), None);
    }
    let detail = if part.accessibility() {
        let mut detail = "Any of these three turns on Orither in the phone’s Accessibility settings. That lets it tap and type on the phone, open apps, and use the microphone and camera when you ask from here.".to_owned();
        if before.sdk < TIRAMISU {
            detail.push_str(" To type, it also reads the text field you are typing in.");
        }
        Some(detail)
    } else if part == Part::Link {
        let sure = before.sdk < TIRAMISU || before.access.is_some_and(|access| access.has(NOTICES));
        Some(if sure { "The phone shows a notification that names this computer." } else { "If the phone allows notifications, one names this computer." }.into())
    } else if part == Part::Background {
        Some("The phone asks you once to allow this on your Wi-Fi. A computer you allow stays allowed: Android would forget it after a week without the cable.".into())
    } else {
        None
    };
    (part.title().into(), detail)
}

/// Something the phone still asks the person for.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Left {
    /// The `access` id to ask with.
    pub id: String,
    pub title: String,
    pub detail: String,
}

/// What came of it: each row as the phone says it is now, and what the person still has to turn on.
/// `asked` is what this run tried to turn on.
pub fn outcome(rows: &mut [Row], access: &Access, asked: &[Grant]) -> Vec<Left> {
    // The phone leads the person to what it says is missing, and to what Bluetooth takes. What works
    // through the helper all the same is not missing, and there its guide has nothing to turn on.
    let asks_for = |need: &str| need == BLUETOOTH || access.items.iter().any(|item| item.lacks(need));
    let refused: Vec<&Grant> = asked.iter().filter(|grant| grant.need.as_ref().is_some_and(|need| !access.has(need) && asks_for(need))).collect();
    for row in rows.iter_mut().filter(|row| row.id.optional() && !matches!(row.state, Progress::Skipped | Progress::TurnedOff)) {
        let works = row.id.things().iter().all(|thing| access.works(thing) || access.turned_off(thing));
        let kept = refused.iter().any(|grant| grant.parts.contains(&row.id));
        (row.state, row.note) = match (works, kept) {
            (true, false) => (Progress::On, None),
            (true, true) => (Progress::Partly, Some("Works now. To keep working, the phone will ask you for one more thing.".into())),
            (false, _) if asks(row.id, access) || kept => (Progress::Asks, Some("The phone will ask you for this.".into())),
            (false, _) => (Progress::Failed, Some("This did not turn on.".into())),
        };
        row.optional = false;
    }
    let mut left: Vec<Left> = Vec::new();
    let mut ask = |need: &str, thing: &str| {
        if let Some((title, detail)) = need_words(need)
            && !left.iter().any(|one| one.title == title)
        {
            left.push(Left { id: thing.into(), title: title.into(), detail: detail.into() });
        }
    };
    for grant in &refused {
        let Some(need) = &grant.need else { continue };
        let lacks = access.items.iter().find(|item| item.lacks(need) && wanted(rows, &item.id));
        // The guide has Bluetooth's under staying connected, as Orither's own notifications below.
        if let Some(thing) = lacks.map(|item| item.id.as_str()).or((need == BLUETOOTH).then_some("background")) {
            ask(need, thing);
        }
    }
    for item in access.items.iter().filter(|item| item.state == "off" && wanted(rows, &item.id)) {
        if let Some(need) = item.missing.first() {
            ask(need, &item.id);
        }
    }
    // The link stands for nothing on the phone's own list: its guide has this under staying connected.
    if asked.iter().any(|grant| grant.need.as_deref() == Some(NOTICES)) && !access.has(NOTICES) {
        ask(NOTICES, "background");
    }
    left
}

/// What the last row says when the helper cannot come back by itself after a restart, and what the
/// person may still do about it. Staying connected is not in question: the link needs no helper.
pub fn after_restart(rows: &mut [Row], access: &Access, network: Network) -> Option<Left> {
    let row = rows.iter_mut().find(|row| row.id == Part::Background && !matches!(row.state, Progress::Skipped | Progress::TurnedOff))?;
    // Android 10 has no Wireless debugging, and some phones refuse Orither the use of it. There is
    // nothing to do about that on the phone, but it is to be known before the first restart.
    if access.item("restarts").is_some_and(|item| item.state == "never") || !access.has(SECURE) {
        if access.works("background") {
            row.state = if row.state == Progress::On { Progress::On } else { Progress::Partly };
            row.note = Some(BY_CABLE.into());
        }
        return None;
    }
    if network == Network::Allowed {
        return None;
    }
    row.state = Progress::Asks;
    row.note = Some(BY_CABLE.into());
    let detail = match network {
        Network::NoWifi => "Connect the phone to Wi\u{2011}Fi first. It asks once on each Wi\u{2011}Fi, so only allow it on one you trust.",
        _ => "The phone asks once on each Wi\u{2011}Fi. Only allow it on one you trust.",
    };
    Some(Left { id: "restarts".into(), title: "Come back by itself after a restart".into(), detail: detail.into() })
}

const BY_CABLE: &str = "It stays connected. After a restart, plug the phone in once to get everything back.";

/// Whether the phone can ask the person for what a row lacks.
fn asks(part: Part, access: &Access) -> bool {
    let lacking = part.things().iter().filter_map(|thing| access.item(thing)).filter(|item| item.state == "off");
    lacking.flat_map(|item| item.missing.first()).any(|need| need_words(need).is_some())
}

fn asked_for(rows: &[Row], part: Part) -> bool {
    rows.iter().any(|row| row.id == part && !matches!(row.state, Progress::Skipped | Progress::TurnedOff))
}

fn wanted(rows: &[Row], thing: &str) -> bool {
    Part::ALL.into_iter().any(|part| part.things().contains(&thing) && asked_for(rows, part))
}

/// What a need is called and is for, where the person can turn it on.
fn need_words(need: &str) -> Option<(&'static str, &'static str)> {
    Some(match need {
        "accessibility" => ("Accessibility", "So that Orither can tap and type on the phone, open apps, and use the microphone and camera."),
        "notification-access" | "restricted-settings" => ("Notification access", "So that the phone’s notifications show here."),
        "battery" => ("Battery", "So that Android does not stop Orither in the background."),
        "autostart" => ("Autostart", "So that Orither comes back after the phone restarts."),
        "all-files" => ("All files", "So that you can open the phone’s files here."),
        NOTICES => ("Orither’s own notifications", "So that the phone tells you when files arrive and when this computer asks for something."),
        BLUETOOTH => ("Nearby devices", "So that the phone finds this computer over Bluetooth."),
        _ => match need.strip_prefix("permission:android.permission.")? {
            "READ_CONTACTS" | "READ_PHONE_STATE" | "READ_CALL_LOG" | "CALL_PHONE" | "ANSWER_PHONE_CALLS" => {
                ("Calls and contacts", "So that you see who calls, and can call from here.")
            }
            "READ_MEDIA_IMAGES" | "READ_MEDIA_VIDEO" | "READ_EXTERNAL_STORAGE" => ("Photos", "So that the phone’s photos and videos show here."),
            "WRITE_EXTERNAL_STORAGE" => ("Files", "So that you can open the phone’s files here."),
            "CAMERA" => ("Camera", "So that this computer can use the phone’s camera."),
            "RECORD_AUDIO" => ("Microphone", "So that this computer can use the phone’s microphone."),
            // The helper, and what only adb can turn on: nothing that the person finds in Settings.
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERYTHING: [Part; 8] = Part::ALL;

    fn access(items: &[(&str, &[&str])], granted: &[&str]) -> Access {
        let item = |thing: &str, missing: &[&str]| Item {
            id: thing.into(),
            state: if missing.is_empty() { "ready" } else { "off" }.into(),
            missing: missing.iter().map(|need| (*need).into()).collect(),
        };
        let things = Part::ALL.into_iter().flat_map(Part::things);
        let items = things.map(|thing| item(thing, items.iter().find(|(id, _)| id == thing).map_or(&[][..], |(_, missing)| missing))).collect();
        Access { items, granted: granted.iter().map(|need| (*need).into()).collect() }
    }

    fn before<'a>(app: App, access: Option<&'a Access>, skip: &'a [Part]) -> Before<'a> {
        Before { sdk: 36, app, linked: false, access, skip }
    }

    fn state(rows: &[Row], part: Part) -> Progress {
        rows.iter().find(|row| row.id == part).unwrap().state
    }

    #[test]
    fn each_android_gets_what_it_knows() {
        let needs = |sdk| -> Vec<String> { grants(sdk, false, &EVERYTHING).into_iter().filter_map(|grant| grant.need).collect() };
        let on = |sdk, need: &str| needs(sdk).iter().any(|known| known.ends_with(need));
        assert!(on(29, "WRITE_EXTERNAL_STORAGE") && !on(29, "all-files") && !on(29, "BLUETOOTH_CONNECT") && !on(29, "POST_NOTIFICATIONS"));
        assert!(on(30, "all-files") && !on(30, "WRITE_EXTERNAL_STORAGE"));
        assert!(on(33, "READ_MEDIA_VIDEO") && !on(33, "READ_EXTERNAL_STORAGE") && on(33, "POST_NOTIFICATIONS"));
        for sdk in 29..=37 {
            let commands: Vec<String> = grants(sdk, true, &EVERYTHING).into_iter().map(|grant| grant.command).collect();
            assert!(!commands.iter().any(|command| command.contains("_SMS")), "Android {sdk}");
            assert_eq!(commands.iter().any(|command| command.contains("ACCESS_RESTRICTED_SETTINGS")), sdk >= 33);
        }
    }

    #[test]
    fn only_xiaomis_get_xiaomis_switches() {
        let has = |xiaomi| grants(36, xiaomi, &EVERYTHING).iter().any(|grant| grant.command.contains(" 10008 "));
        assert!(has(true) && !has(false));
    }

    #[test]
    fn nothing_is_turned_on_for_an_unticked_row() {
        let wanted = [Part::App, Part::Link, Part::Media];
        let commands: Vec<String> = grants(36, true, &wanted).into_iter().map(|grant| grant.command).collect();
        assert!(!commands.iter().any(|command| command.contains("accessibility") || command.contains("CAMERA") || command.contains("RECORD_AUDIO") || command.contains("10021")));
        assert!(commands.iter().any(|command| command.contains("MANAGE_EXTERNAL_STORAGE")));
        // Without control only, the screen and the sound still take the switch, and control goes off on the phone.
        let without = [Part::App, Part::Link, Part::Screen];
        assert!(grants(36, false, &without).iter().any(|grant| grant.need.as_deref() == Some("accessibility")));
    }

    #[test]
    fn a_phone_whose_microphone_and_camera_are_wanted_may_use_both_without_the_helper() {
        for sdk in [29, 36] {
            let needs: Vec<_> = grants(sdk, false, &[Part::Sound]).into_iter().filter_map(|grant| grant.need).collect();
            for name in ["CAMERA", "RECORD_AUDIO"] {
                assert!(needs.contains(&format!("permission:android.permission.{name}")), "{name} on {sdk}");
            }
        }
    }

    #[test]
    fn an_unticked_row_goes_off_only_if_it_was_not_on() {
        let nothing = access(&[("touch", &["extended"]), ("typing", &["extended"])], &[]);
        assert_eq!(to_turn_off(Some(&nothing), &[Part::Control]), ["touch", "typing"]);
        assert_eq!(to_turn_off(None, &[Part::Control]), ["touch", "typing"]);
        let on = access(&[], &[]);
        assert!(to_turn_off(Some(&on), &[Part::Control]).is_empty());
        // Notifications and texts are in use, whatever becomes of the contacts.
        let partly = access(&[("contacts", &["permission:x"]), ("calls", &["turned-off"])], &[]);
        assert_eq!(to_turn_off(Some(&partly), &[Part::People]), ["contacts"]);
    }

    #[test]
    fn a_row_that_is_partly_on_says_what_it_turns_on() {
        let phone = access(&[("contacts", &["permission:x"]), ("whatsapp", &["permission:x"]), ("touch", &["extended"]), ("typing", &["extended"])], &[]);
        let rows = rows(&before(App::Ready, Some(&phone), &[]));
        let note = |part| rows.iter().find(|row| row.id == part).unwrap().note.as_deref();
        assert_eq!(note(Part::People), Some("Off now: WhatsApp chats, contacts."));
        // All of it is off, as on a new phone: the row's title says it.
        assert_eq!(note(Part::Control), None);
        assert_eq!(state(&rows, Part::People), Progress::Will);
    }

    #[test]
    fn a_row_that_is_on_or_was_turned_off_is_locked() {
        let phone = access(&[("touch", &["turned-off"]), ("typing", &["turned-off"]), ("photos", &["permission:x"])], &[]);
        let rows = rows(&before(App::Ready, Some(&phone), &[Part::Media, Part::People, Part::Control]));
        assert_eq!(state(&rows, Part::App), Progress::On);
        assert_eq!(state(&rows, Part::Control), Progress::TurnedOff);
        // Unticked before, but on since: it cannot be unticked.
        assert_eq!(state(&rows, Part::People), Progress::On);
        assert_eq!(state(&rows, Part::Media), Progress::Skipped);
        assert!(rows.iter().filter(|row| row.optional).all(|row| row.id == Part::Media));
    }

    #[test]
    fn accessibility_is_named_in_every_row_that_takes_it() {
        for sdk in [29, 36] {
            let rows = rows(&Before { sdk, ..before(App::Missing, None, &[]) });
            for row in rows {
                let named = row.detail.as_deref().is_some_and(|detail| detail.contains("Accessibility settings"));
                assert_eq!(named, row.id.accessibility(), "{:?}", row.id);
                let reads = row.detail.is_some_and(|detail| detail.contains("reads the text field"));
                assert_eq!(reads, named && sdk < 33);
            }
        }
    }

    #[test]
    fn the_smaller_app_is_named_before_it_is_replaced() {
        let rows = rows(&before(App::Basic, None, &[]));
        assert!(rows[0].title.contains("full one") && rows[0].detail.as_deref().unwrap().contains("links and settings stay"));
        assert_eq!(rows[0].state, Progress::Will);
    }

    #[test]
    fn a_refusal_is_asked_for_on_the_phone_and_costs_nothing_else() {
        let asked = grants(36, true, &EVERYTHING);
        // A Xiaomi that lets the shell grant nothing, with the helper running all the same: control works through that.
        let phone = access(
            &[("notifications", &["notification-access"]), ("whatsapp", &["notification-access"]), ("background", &["battery", "autostart"]), ("restarts", &["autostart"])],
            &["permission:android.permission.READ_CONTACTS"],
        );
        let mut list = rows(&before(App::Ready, None, &[Part::Media]));
        let left = outcome(&mut list, &phone, &asked);
        assert_eq!(state(&list, Part::People), Progress::Asks);
        assert_eq!(state(&list, Part::Control), Progress::On);
        assert_eq!(state(&list, Part::Background), Progress::Asks);
        assert_eq!(state(&list, Part::Media), Progress::Skipped);
        // The phone has nothing to turn on where it misses nothing, and nothing is asked for twice.
        assert!(!left.iter().any(|one| one.title == "Accessibility"));
        assert_eq!(left.last().unwrap().title, "Orither’s own notifications");
        let mut titles: Vec<_> = left.iter().map(|one| one.title.as_str()).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), left.len());
    }

    #[test]
    fn each_permission_is_named_and_asked_for_where_the_phone_asks() {
        let permission = |name: &str| format!("permission:android.permission.{name}");
        let calls = [permission("READ_CALL_LOG"), permission("READ_CONTACTS")];
        let calls: Vec<&str> = calls.iter().map(String::as_str).collect();
        let images = permission("READ_MEDIA_IMAGES");
        let phone = access(&[("calls", &calls), ("contacts", &calls[1..]), ("photos", &[&images]), ("files", &["all-files"])], &["accessibility", "notification-access", "battery", NOTICES, BLUETOOTH]);
        let mut list = rows(&before(App::Ready, None, &[]));
        // The camera was refused too, but works through the helper: the phone has nothing to ask.
        let left = outcome(&mut list, &phone, &grants(36, false, &EVERYTHING));
        let said: Vec<_> = left.iter().map(|one| (one.id.as_str(), one.title.as_str())).collect();
        assert_eq!(said, [("calls", "Calls and contacts"), ("photos", "Photos"), ("files", "All files")]);
    }

    #[test]
    fn a_phone_that_needs_the_cable_after_each_restart_says_so_at_the_end() {
        let last = |sdk, phone: Access, network| {
            let mut list = rows(&Before { sdk, app: App::Ready, linked: true, access: None, skip: &[] });
            let left = outcome(&mut list, &phone, &grants(sdk, true, &[Part::Background]));
            assert_eq!((left, after_restart(&mut list, &phone, network)), (vec![], None));
            let row = list.pop().unwrap();
            (row.state, row.note.unwrap())
        };
        let mut old = access(&[], &["battery", "autostart", SECURE]);
        old.items.iter_mut().filter(|item| item.id == "restarts").for_each(|item| item.state = "never".into());
        assert_eq!(last(29, old, Network::Never), (Progress::On, BY_CABLE.into()));
        // A Xiaomi that keeps from Orither what only adb can give. Its helper may not even run.
        for network in [Network::Permission, Network::Unknown] {
            let refusing = access(&[("restarts", &["extended"])], &["battery", "autostart", BLUETOOTH]);
            assert_eq!(last(36, refusing, network), (Progress::Partly, BY_CABLE.into()));
        }
    }

    #[test]
    fn a_notification_is_only_promised_where_the_phone_shows_one() {
        let promised = |sdk, access: Option<&Access>| {
            let rows = rows(&Before { sdk, ..before(App::Ready, access, &[]) });
            rows[1].detail.as_deref().unwrap().starts_with("The phone shows")
        };
        assert!(promised(32, None) && promised(36, Some(&access(&[], &[NOTICES]))));
        assert!(!promised(36, None) && !promised(36, Some(&access(&[], &[]))));
    }

    #[test]
    fn everything_on_leaves_nothing() {
        let asked = grants(36, false, &EVERYTHING);
        let needs: Vec<&str> = asked.iter().filter_map(|grant| grant.need.as_deref()).collect();
        let mut list = rows(&before(App::Ready, None, &[]));
        assert!(outcome(&mut list, &access(&[], &needs), &asked).is_empty());
        assert!(list.iter().filter(|row| row.id.optional()).all(|row| row.state == Progress::On));
    }

    #[test]
    fn what_only_adb_turns_on_is_not_asked_of_the_person() {
        let mut list = rows(&before(App::Ready, None, &[]));
        let phone = access(&[("screen", &["extended"]), ("apps", &["extended"]), ("app-windows", &["extended"]), ("handoff", &["extended"])], &[]);
        assert!(outcome(&mut list, &phone, &[]).is_empty());
        assert_eq!(state(&list, Part::Screen), Progress::Failed);
    }

    #[test]
    fn a_restart_is_only_promised_where_it_was_allowed() {
        let list = |sdk, network| {
            let mut list = rows(&Before { sdk, app: App::Ready, linked: true, access: None, skip: &[] });
            let phone = access(&[("restarts", &["network"])], &[SECURE]);
            let mut left = outcome(&mut list, &phone, &[]);
            left.extend(after_restart(&mut list, &phone, network));
            let row = list.pop().unwrap();
            (row.state, row.title, left)
        };
        for network in [Network::Unknown, Network::Once, Network::Refused, Network::NoWifi] {
            let (state, _, left) = list(36, network);
            assert_eq!((state, left.len(), left[0].id.as_str()), (Progress::Asks, 1, "restarts"), "{network:?}");
        }
        let mut allowed = rows(&Before { sdk: 36, app: App::Ready, linked: true, access: None, skip: &[] });
        let phone = access(&[], &[SECURE]);
        assert!(outcome(&mut allowed, &phone, &[]).is_empty() && after_restart(&mut allowed, &phone, Network::Allowed).is_none());
        assert_eq!(state(&allowed, Part::Background), Progress::On);
        // Unticked means not asked, and nothing left to do.
        let mut skipped = rows(&Before { sdk: 36, app: App::Ready, linked: true, access: None, skip: &[Part::Background] });
        assert_eq!(after_restart(&mut skipped, &phone, Network::Unknown), None);
        assert!(!list(29, Network::Never).1.contains("restarts"));
    }
}
