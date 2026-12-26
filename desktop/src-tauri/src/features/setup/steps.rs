//! The way from a phone out of its pocket to USB debugging, in the words of its own menus.
//!
//! Each brand names and places these rows its own way, and each path here says where it comes from:
//! the maker's own pages first, guides where the maker says nothing. A language stands here only where
//! every word of a brand's path has a source in it; otherwise the menus' words stay English. Words in a
//! menu are never translated here. Sources were read in December 2026.
//!
//! The whole way is on the screen at once, in at most three steps, and nobody has to come back to the
//! computer on it: the computer sees debugging come on, whatever the person did to get there.

use serde::{Deserialize, Serialize};

use crate::usb::Brand;

/// One thing for the person to do on the phone, with a drawing of where.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Step {
    pub id: &'static str,
    /// To be read at arm's length.
    pub title: String,
    /// What nearly everybody needs to know besides.
    pub detail: Option<String>,
    /// Another way, for whoever does not find it.
    pub help: Option<String>,
    /// What to type into the search in Settings, where that is known to lead right there.
    pub search: Option<String>,
    /// The rows to tap before the one on `screen`, from Settings on. None if the person is there already.
    pub path: Vec<String>,
    /// Whether the computer sees by itself when it is done.
    pub watched: bool,
    pub screen: Screen,
}

/// The part of the phone's screen that a step is about.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Screen {
    pub title: String,
    pub rows: Vec<String>,
    /// What to tap: one of `rows`, or a button.
    pub press: String,
    #[serde(rename = "as")]
    pub kind: Press,
    /// How often.
    pub times: Option<u8>,
    /// A box to tick before.
    pub tick: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Press {
    Row,
    Switch,
    Button,
}

/// A language that menus are known in.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    It,
}

impl Language {
    const ALL: [Self; 2] = [Self::En, Self::It];

    /// The language of a locale, `it-IT` or `it_IT.UTF-8`, if menus are known in it.
    pub fn of(locale: &str) -> Option<Self> {
        match locale.get(..2)?.to_ascii_lowercase().as_str() {
            "en" => Some(Self::En),
            "it" => Some(Self::It),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::It => "it",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::It => "Italiano",
        }
    }
}

/// The language that this computer shows its own menus in, or English where the phones' menus are not
/// known in it.
pub fn computers_language() -> Language {
    computers_locale().as_deref().and_then(Language::of).unwrap_or_default()
}

/// As POSIX has it: the first of these that says something counts.
#[cfg(unix)]
fn computers_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| std::env::var(name).ok()).find(|locale| !locale.is_empty())
}

#[cfg(windows)]
fn computers_locale() -> Option<String> {
    let mut name = [0; 85];
    // SAFETY: Windows writes at most as much as the buffer holds, which is the longest name there is.
    let written = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    usize::try_from(written).ok().and_then(|written| name.get(..written.checked_sub(1)?)).map(String::from_utf16_lossy)
}

/// A brand's menus on the way to USB debugging, in one language.
struct Menus {
    settings: &'static str,
    /// The row in Settings that leads to the phone's versions.
    about: &'static str,
    /// What to open there before the row to tap seven times.
    versions: Option<&'static str>,
    build: &'static str,
    /// The row in Settings that holds Developer options. None where they stand in Settings itself.
    place: Option<&'static str>,
    developer: &'static str,
    debugging: &'static str,
    /// Whether the search in Settings leads to the build number, and to the switch right after it: seen on
    /// a phone, or said by its maker.
    search: bool,
    /// Other names and places that some phones of the brand have, said under "Can't find it?".
    elsewhere: Elsewhere,
}

/// Said in English around the menus' own words, like every sentence.
#[derive(Default, Clone, Copy)]
struct Elsewhere {
    about: Option<&'static str>,
    build: Option<&'static str>,
    /// Where on its page the build number is.
    at: Option<&'static str>,
    place: Option<&'static str>,
    debugging: Option<&'static str>,
    /// Said right away where many phones of the brand do not let the switch move.
    grey: Option<&'static str>,
}

/// Android's own words, which stock phones show and most makers keep.
/// AOSP, packages/apps/Settings and frameworks/base/packages/SettingsLib, android16-release,
/// values and values-it (android.googlesource.com).
const DEVELOPER: &str = "Developer options";
const DEBUGGING: &str = "USB debugging";
const DEVELOPER_IT: &str = "Opzioni sviluppatore";
const DEBUGGING_IT: &str = "Debug USB";

/// A brand's menus in `language`, or none where a word of them has no source.
fn menus(brand: Brand, language: Language) -> Option<Menus> {
    let english = |about, versions, build, place, elsewhere| Menus {
        settings: "Settings", about, versions, build, place, developer: DEVELOPER, debugging: DEBUGGING, search: false, elsewhere,
    };
    let italian = |about, versions, build, place, elsewhere| Menus {
        settings: "Impostazioni", about, versions, build, place, developer: DEVELOPER_IT, debugging: DEBUGGING_IT, search: false, elsewhere,
    };
    Some(match (brand, language) {
        // developer.android.com/studio/debug/dev-options, and AOSP as above. The search and the places on
        // the pages: seen on Google's own images of Android 16.
        (Brand::Google | Brand::Other, Language::En) => Menus {
            search: brand == Brand::Google,
            ..english("About phone", None, "Build number", Some("System"), Elsewhere {
                // Said of tablets by AOSP (about_settings, product="tablet").
                about: Some("On a tablet it is “About tablet”."),
                at: Some("It is at the very bottom."),
                debugging: Some("It is far down the page, under “Debugging”."),
                ..Default::default()
            })
        },
        // AOSP values-it, and support.google.com/pixelphone/answer/6398243?hl=it.
        (Brand::Google, Language::It) => italian("Informazioni sullo smartphone", None, "Numero build", Some("Sistema"), Elsewhere {
            about: Some("On older phones it is “Informazioni sul telefono”."),
            at: Some("It is at the very bottom."),
            ..Default::default()
        }),
        // Maker: mi.com/global/support/faq/details/KA-503358 (HyperOS) and KA-168765 (under
        // "Detailed info and specs"); MIUI 14 user guide, mi.com/uk, for "MIUI version".
        (Brand::Xiaomi, Language::En) => english("About phone", None, "OS version", Some("Additional settings"), Elsewhere {
            build: Some("Older phones call it “MIUI version”. On some it is under “Detailed info and specs”."),
            ..Default::default()
        }),
        // Maker: samsung.com/uk, "How do I turn on the Developer Options menu", and
        // samsung.com/us/support/answer/ANS10003430 for the place. That Auto Blocker greys the switch
        // out: two guides (getandora.in, makeuseof.com), not Samsung; its place: samsung.com/ae.
        (Brand::Samsung, Language::En) => english("About phone", Some("Software information"), "Build number", None, Elsewhere {
            grey: Some("Is it grey? Turn off “Auto Blocker” first: Settings, then “Security and privacy”. You can turn it on again after setup."),
            ..Default::default()
        }),
        // Maker: support.oppo.com (aid=neu9332), ColorOS 14 to 16.
        (Brand::Oppo, Language::En) => english("About device", Some("Version"), "Version No.", Some("System & update"), Elsewhere {
            place: Some("Older phones have it under “Additional Settings”."),
            ..Default::default()
        }),
        // Maker: realme.com/in/support/kw/doc/2242998, realme UI 6 and 7.
        (Brand::Realme, Language::En) => english("About device", Some("Version"), "Build number", Some("System & updates"), Elsewhere {
            about: Some("On some phones it is “About phone”."),
            build: Some("On some phones it is “Version number”."),
            place: Some("Older phones have it under “Additional settings”."),
            ..Default::default()
        }),
        // No page of the maker's found. Two guides: movtron.com and the OnePlus community.
        (Brand::OnePlus, Language::En) => english("About device", Some("Version"), "Build number", Some("System & updates"), Elsewhere {
            // One guide (cashify.in).
            build: Some("On some phones it is “Version No.”."),
            ..Default::default()
        }),
        // Maker: the user manuals of 2026 and 2025 (eu-exstatic-vivofs.vivo.com).
        (Brand::Vivo, Language::En) => english("About phone", Some("Version info"), "Software version", Some("System management"), Elsewhere {
            build: Some("Older phones have “Software information”, then “Version”."),
            ..Default::default()
        }),
        // Maker: the Italian user manual of November 2024 (asia-exstatic-vivofs.vivo.com).
        (Brand::Vivo, Language::It) => {
            italian("Informazioni sul telefono", Some("Informazioni software"), "Versione", Some("Gestione del sistema"), Elsewhere::default())
        }
        // Maker: honor.com/ae-en/blog/how-to-use-android-developer-options. The switch for charging
        // only: movtron.com and the HONOR UK forum.
        (Brand::Honor, Language::En) => english("About phone", None, "Build number", Some("System and updates"), Elsewhere {
            debugging: Some("Does nothing happen here? Turn on “Allow ADB debugging in charge only mode” too, a little further down."),
            ..Default::default()
        }),
        // A copy of the maker's manual for the first and the third; two guides for the others.
        (Brand::Honor, Language::It) => {
            italian("Informazioni sul telefono", None, "Numero build", Some("Sistema e aggiornamenti"), Elsewhere::default())
        }
        // Maker: consumer.huawei.com/en/support/content/en-us00407281, also for the switch.
        (Brand::Huawei, Language::En) => english("About phone", None, "Build number", Some("System & updates"), Elsewhere {
            about: Some("Or type “Software version” in the search at the top of Settings."),
            debugging: Some("Does nothing happen here? Turn on “Allow ADB debugging in charge only mode” too, a little further down."),
            ..Default::default()
        }),
        // Maker: en-us.support.motorola.com, a_id/160067. "Device identifiers": movtron.com and
        // att.com for the moto g of 2025.
        (Brand::Motorola, Language::En) => english("About phone", None, "Build number", Some("System"), Elsewhere {
            build: Some("On some newer phones it is under “Device identifiers”."),
            ..Default::default()
        }),
        // Maker: the Italian page of the same, for older models.
        (Brand::Motorola, Language::It) => italian("Informazioni sul telefono", None, "Numero build", Some("Sistema"), Elsewhere::default()),
        // Not every word has a source: Xiaomi's own pages disagree on two rows of HyperOS, Samsung's on
        // the build number, OPPO's "Version No." and Huawei's rows were not found, OnePlus has one guide.
        _ => return None,
    })
}

/// The languages that a brand's whole path is known in.
pub fn languages(brand: Brand) -> impl Iterator<Item = Language> {
    Language::ALL.into_iter().filter(move |language| menus(brand, *language).is_some())
}

/// The way from the home screen to USB debugging, in `wanted` where the brand is known in it.
pub fn to_debugging(brand: Brand, wanted: Language) -> (Vec<Step>, Language) {
    let known = menus(brand, wanted).map(|menus| (menus, wanted));
    let (menus, language) = known.unwrap_or_else(|| (menus(brand, Language::En).expect("every brand has English menus"), Language::En));
    let Menus { settings, about, versions, build, place, developer, debugging, search, elsewhere } = menus;
    let page = versions.unwrap_or(about);

    let mut steps = Vec::new();
    let mut seven = step("build", format!("Tap “{build}” 7 times"), page, build);
    seven.screen.times = Some(7);
    if search {
        seven = seven.searched(build).detailed("If the phone has a PIN, it asks for it at the end.");
        seven.path = [Some(settings), Some(about), versions].into_iter().flatten().map(str::to_owned).collect();
        seven.help = help([elsewhere.at, elsewhere.about, elsewhere.build]);
    } else {
        let mut open = step("about", format!("Open “{page}”"), if versions.is_some() { about } else { settings }, page);
        open.path = [Some(settings), versions.map(|_| about)].into_iter().flatten().map(str::to_owned).collect();
        open.help = help([elsewhere.about]).or_else(|| Some(find(about, settings)));
        steps.push(open);
        let at = elsewhere.at.map_or_else(String::new, |at| format!("{at} "));
        seven = seven.detailed(&format!("{at}If the phone has a PIN, it asks for it at the end."));
        seven.help = help([elsewhere.build]).or_else(|| Some(find(build, settings)));
    }
    steps.push(seven);

    let mut last = step("debugging", format!("Turn on “{debugging}”"), developer, debugging);
    last.path = [Some(settings), place, Some(developer)].into_iter().flatten().map(str::to_owned).collect();
    last.watched = true;
    last.screen.kind = Press::Switch;
    if search {
        // Seen on Android 16: the search knows the switch only once it was closed and opened again.
        last = last.searched(debugging).detailed(&format!("Go back to the first page of {settings} before you search. At the end, tap OK."));
        last.help = help([elsewhere.debugging, elsewhere.place]);
    } else {
        last = last.detailed(elsewhere.grey.unwrap_or("It is far down the page. At the end, tap OK."));
        last.help = help([elsewhere.place, elsewhere.debugging]).or_else(|| Some(find(debugging, settings)));
    }
    steps.push(last);
    (steps, language)
}

fn help<const N: usize>(sentences: [Option<&str>; N]) -> Option<String> {
    let said: Vec<&str> = sentences.into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// One guide (movtron.com/enable-usb-debugging): the search in Settings finds these rows by name.
fn find(row: &str, settings: &str) -> String {
    format!("Or type “{row}” in the search at the top of {settings}.")
}

fn step(id: &'static str, title: String, screen: &str, press: &str) -> Step {
    let screen = Screen { title: screen.into(), rows: vec![press.into()], press: press.into(), kind: Press::Row, times: None, tick: None };
    Step { id, title, detail: None, help: None, search: None, path: Vec::new(), watched: false, screen }
}

impl Step {
    fn detailed(mut self, detail: &str) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Found by typing what `row` is called. The search does not mind small letters.
    fn searched(mut self, row: &str) -> Self {
        self.search = Some(row.to_lowercase());
        self
    }

    /// A question of the phone's, answered with the button `press`.
    fn asked(mut self) -> Self {
        self.watched = true;
        self.screen.rows.clear();
        self.screen.kind = Press::Button;
        self
    }
}

/// Android's question whether this computer may debug the phone. AOSP, packages/SystemUI,
/// android16-release: usb_debugging_title, usb_debugging_always, usb_debugging_allow. Makers may
/// word it their own way; none was found.
pub fn allow(language: Language) -> Step {
    let (title, tick, button) = match language {
        Language::En => ("Allow USB debugging?", "Always allow from this computer", "Allow"),
        Language::It => ("Consentire debug USB?", "Consenti sempre da questo computer", "Consenti"),
    };
    let mut step = step("allow", format!("Tap “{button}” on your phone"), title, button).asked();
    step.detail = Some(format!("Tick “{tick}” first, so that it asks only once."));
    step.screen.tick = Some(tick.into());
    step
}

/// The phone asks whether to install, as Xiaomi's do with "Install via USB" on. The words of that
/// question are not confirmed by any source: only that it has a button to install (gnirehtet issue 514
/// and others tell of the refusal).
pub fn install() -> Step {
    step("install", "Tap “Install” on your phone".into(), "Install via USB", "Install").asked()
}

/// Play Protect may want to look at an app it has not seen before, also one that adb installs.
pub fn play_protect() -> Step {
    let mut step = step("play-protect", "Answer Play Protect on your phone".into(), "Google Play Protect", "Install").asked();
    step.detail = Some("It checks apps it does not know yet. Let it scan Orither if it offers to, then go on with the install.".into());
    step
}

/// The phone links only to whoever holds it open, and shows none of its questions while it is locked.
pub fn unlock() -> Step {
    step("unlock", "Unlock your phone".into(), "", "Unlock").detailed("Setup goes on once it is open in front of you.").asked()
}

/// Android's question whether Wireless debugging may be used on the Wi-Fi the phone is on. `again` is for
/// whoever allowed it without the tick. Words: Android 16's own, in both languages.
pub fn network(language: Language, again: bool) -> Step {
    let (title, tick, button) = match language {
        Language::En => ("Allow wireless debugging on this network?", "Always allow on this network", "Allow"),
        Language::It => ("Consentire il debug wireless su questa rete?", "Consenti sempre su questa rete", "Consenti"),
    };
    let mut step = step("network", format!("Tap “{button}” on your phone once more"), title, button).asked();
    step.detail = Some(if again {
        format!("This time tick “{tick}” first. Without the tick, the phone forgets it when it restarts.")
    } else {
        format!("Tick “{tick}” first. Then everything comes back by itself after the phone restarts. Only do this on a Wi\u{2011}Fi you trust.")
    });
    step.screen.tick = Some(tick.into());
    step
}

/// The same question, once it was closed or not answered.
pub fn network_again(language: Language) -> Step {
    let mut step = network(language, false);
    step.title = "Shall the phone ask again?".into();
    step
}

/// Orither on the phone did not come back, so that it cannot ask.
pub fn no_answer() -> Step {
    step("no-answer", "Orither on the phone does not answer".into(), "", "").detailed("Unlock the phone and leave the cable in. Then let it ask again.")
}

/// Xiaomi's switch for installing from a computer. Guides: adbkit.com and getandora.in, also for
/// the account and the SIM card, which not every phone asks for.
pub fn install_via_usb() -> Vec<Step> {
    let mut step = step("install-via-usb", "Turn on “Install via USB”".into(), DEVELOPER, "Install via USB")
        .detailed("It is below “USB debugging”. The phone may want a Xiaomi account and a SIM card for this.");
    step.path = vec!["Settings".into(), "Additional settings".into(), DEVELOPER.into()];
    step.screen.rows = vec![DEBUGGING.into(), "Install via USB".into()];
    step.screen.kind = Press::Switch;
    vec![step]
}

/// Where a phone's maker has its driver for Windows, as far as Android's own list knows a page that still
/// answers (developer.android.com/studio/run/oem-usb, December 2026). Google's serves the Pixels.
pub fn driver_page(brand: Brand) -> Option<&'static str> {
    Some(match brand {
        Brand::Google => "https://developer.android.com/studio/run/win-usb",
        Brand::Samsung => "https://developer.samsung.com/android-usb-driver",
        Brand::Motorola => "https://en-us.support.motorola.com/app/usb-drivers",
        Brand::Huawei => "https://consumer.huawei.com/en/support/",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRANDS: [Brand; 11] = [
        Brand::Xiaomi, Brand::Samsung, Brand::Google, Brand::OnePlus, Brand::Oppo, Brand::Realme,
        Brand::Vivo, Brand::Honor, Brand::Huawei, Brand::Motorola, Brand::Other,
    ];

    #[test]
    fn every_brand_has_a_whole_way_there() {
        for brand in BRANDS {
            for language in languages(brand) {
                let (steps, used) = to_debugging(brand, language);
                assert_eq!(used, language, "{brand:?}");
                assert!((2..=3).contains(&steps.len()), "{brand:?}");
                assert_eq!(steps.iter().filter(|step| step.screen.times == Some(7)).count(), 1);
                // Only the last is seen by the computer, and it ends the way.
                assert_eq!(steps.iter().map(|step| step.watched).collect::<Vec<_>>(), [vec![false; steps.len() - 1], vec![true]].concat());
                let settings = steps[0].path[0].clone();
                let mut at = None;
                for step in &steps {
                    assert!(step.screen.rows.contains(&step.screen.press), "{brand:?}: {step:?}");
                    assert!(step.title.contains(&step.screen.press), "{brand:?}: {step:?}");
                    assert!(step.help.is_some(), "{brand:?}: {step:?}");
                    // Each starts from Settings, or where the one before it led, and ends on its own page.
                    assert!(step.path.first().is_some_and(|first| *first == settings) || step.path.is_empty() && at.is_some(), "{brand:?}: {step:?}");
                    assert_eq!(step.path.last().or(at.as_ref()), Some(&step.screen.title), "{brand:?}: {step:?}");
                    at = Some(step.screen.press.clone());
                }
            }
        }
    }

    #[test]
    fn stock_android_is_searched_and_told_where_to_start_again() {
        let (steps, _) = to_debugging(Brand::Google, Language::En);
        assert_eq!(steps.iter().map(|step| step.search.as_deref()).collect::<Vec<_>>(), [Some("build number"), Some("usb debugging")]);
        assert!(steps[1].detail.as_deref().unwrap().contains("first page of Settings"));
        assert_eq!(steps[1].path, ["Settings", "System", "Developer options"]);
        assert!(to_debugging(Brand::Xiaomi, Language::En).0.iter().all(|step| step.search.is_none()));
    }

    #[test]
    fn a_language_without_sources_stays_english_as_a_whole() {
        let (steps, language) = to_debugging(Brand::Samsung, Language::It);
        assert_eq!(language, Language::En);
        assert!(steps.iter().all(|step| !step.screen.title.contains("Impostazioni")));
        assert_eq!(languages(Brand::Google).collect::<Vec<_>>(), [Language::En, Language::It]);
        assert_eq!(languages(Brand::Xiaomi).collect::<Vec<_>>(), [Language::En]);
        assert_eq!(to_debugging(Brand::Google, Language::It).1, Language::It);
    }

    #[test]
    fn samsungs_developer_options_stand_in_settings_itself() {
        let (steps, _) = to_debugging(Brand::Samsung, Language::En);
        assert_eq!(steps[0].path, ["Settings", "About phone"]);
        assert_eq!((steps[0].screen.press.as_str(), steps[1].path.len()), ("Software information", 0));
        assert_eq!(steps[2].path, ["Settings", "Developer options"]);
        assert!(steps[2].detail.as_deref().unwrap().contains("Auto Blocker"));
    }

    #[test]
    fn locales_name_their_language() {
        assert_eq!(Language::of("it-IT"), Some(Language::It));
        assert_eq!(Language::of("en_GB.UTF-8"), Some(Language::En));
        assert_eq!(Language::of("de-DE"), None);
        assert_eq!(Language::of("C"), None);
        assert_eq!(Language::of(""), None);
    }
}
