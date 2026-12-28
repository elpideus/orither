//! What a phone is and looks like here: what it says of itself, and what the person made of that on
//! this computer. The phone goes on being called what it is called; a name given here is this
//! computer's own, and everything here uses it.
//!
//! - `devices/choose {peer, chosen}` keeps the person's choice. What is missing in it is as the phone says.
//! - `devices/look {path}` answers a picture of the person's as something to crop: `{src, width, height}`.
//! - `devices/crop {path, x, y, side}` cuts a square out of it, in parts of its width and height, and
//!   answers what to choose it by.
//!
//! A phone in turn asks this computer `system/about`, see [`computer`].

mod computer;
mod picture;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use async_trait::async_trait;
use orither_link::{Node, Peer, PeerId, PeerStatus, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime, async_runtime};

use super::{Feature, Phone};
use crate::preferences;

/// Where what is known of each phone is kept.
const KEPT: &str = "devices";
/// The longest name anything here goes by.
const LONGEST: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Form {
    Phone,
    Flip,
    Fold,
    Tablet,
}

/// A hole in the screen, or a bay at its top edge, in pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Cut {
    kind: CutKind,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum CutKind {
    Hole,
    Pill,
    Drop,
    Notch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Screen {
    width: u32,
    height: u32,
    mm: Option<[f32; 2]>,
    corner: f32,
    cut: Option<Cut>,
}

/// What a phone says of itself in `system/about`, as `look`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Said {
    maker: String,
    brand: String,
    /// The name it is sold as, or its code where it has none.
    model: String,
    /// Its maker's code for the model. The app says it since 1.0.0.
    #[serde(default)]
    code: String,
    form: Form,
    screen: Option<Screen>,
}

/// What the person chose for a phone here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Chosen {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    brand: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    /// Which form is drawn, and in which colour. The UI knows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    drawn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
}

impl Chosen {
    /// Names without what no line can show, and none at all where nothing is left.
    fn tidy(self) -> Self {
        let words = |given: Option<String>| given.map(|words| tidy(&words)).filter(|words| !words.is_empty());
        Self { name: words(self.name), brand: words(self.brand), model: words(self.model), ..self }
    }
}

/// The words without what no line can show, and no longer than a line.
pub fn tidy(words: &str) -> String {
    let plain: String = words.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    said: Option<Said>,
    chosen: Chosen,
}

/// What is kept of every phone, by its id.
#[derive(Clone)]
pub struct Known(Arc<Mutex<HashMap<String, Kept>>>);

/// A phone as the UI gets it.
#[derive(Serialize)]
pub struct Shown {
    #[serde(flatten)]
    status: PeerStatus,
    looks: Looks,
}

#[derive(Serialize)]
struct Looks {
    /// What the phone itself is called.
    name: String,
    #[serde(flatten)]
    kept: Kept,
}

impl Known {
    pub fn read(app: &AppHandle) -> Self {
        Self(Arc::new(Mutex::new(preferences::read(app, KEPT).unwrap_or_default())))
    }

    /// `peers`, each under the name it has here.
    pub fn named(&self, mut peers: Vec<PeerStatus>) -> Vec<PeerStatus> {
        let kept = self.0.lock().unwrap();
        for status in &mut peers {
            if let Some(name) = kept.get(&status.peer.id.to_string()).and_then(|kept| kept.chosen.name.as_ref()) {
                status.peer.device.name.clone_from(name);
            }
        }
        peers
    }

    pub fn shown(&self, node: &Node) -> Vec<Shown> {
        let peers = node.peers();
        let names: Vec<String> = peers.iter().map(|status| status.peer.device.name.clone()).collect();
        let named = self.named(peers);
        let kept = self.0.lock().unwrap();
        let looks = |status: &PeerStatus, name| Looks { name, kept: kept.get(&status.peer.id.to_string()).cloned().unwrap_or_default() };
        named.into_iter().zip(names).map(|(status, name)| Shown { looks: looks(&status, name), status }).collect()
    }

    /// Changes what is kept, and says whether it is another thing now.
    fn change(&self, app: &AppHandle, how: impl FnOnce(&mut HashMap<String, Kept>)) -> bool {
        let mut kept = self.0.lock().unwrap();
        let before = kept.clone();
        how(&mut kept);
        let changed = *kept != before;
        if changed {
            preferences::write(app, KEPT, &*kept);
        }
        changed
    }

    /// Takes away the pictures that no phone has any more.
    fn tidy_pictures(&self, app: &AppHandle) {
        let kept = self.0.lock().unwrap();
        let used: Vec<&str> = kept.values().filter_map(|kept| kept.chosen.picture.as_deref()).collect();
        if let Ok(folder) = pictures(app) {
            picture::keep_only(&folder, &used);
        }
    }

    /// Nothing is kept of a phone that is not linked any more.
    pub fn forget(&self, app: &AppHandle, peer: &PeerId) {
        self.change(app, |kept| {
            kept.remove(&peer.to_string());
        });
        self.tidy_pictures(app);
    }
}

/// The new link to a phone is asked what it is before it takes the old one's place, so what the
/// person chose is given to what is known by then.
fn hand_over(kept: &mut HashMap<String, Kept>, old: &PeerId, new: &PeerId) {
    let Some(before) = kept.remove(&old.to_string()) else { return };
    let now = kept.entry(new.to_string()).or_default();
    now.said = now.said.take().or(before.said);
    if now.chosen == Chosen::default() {
        now.chosen = before.chosen;
    }
}

fn pictures<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("devices"))
}

/// The file of a picture that was chosen, for the window.
pub fn picture_file<R: Runtime>(app: &AppHandle<R>, body: &Value) -> Result<PathBuf> {
    picture::file(&pictures(app)?, body["picture"].as_str().context("no picture")?)
}

pub struct Devices(Phone);

impl Devices {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        Arc::new(Self(phone))
    }

    async fn choose(&self, body: &Value) -> Result<Value> {
        let peer: PeerId = body["peer"].as_str().context("no phone")?.parse().context("invalid device id")?;
        let chosen: Chosen = serde_json::from_value(body["chosen"].clone())?;
        self.0.known.change(&self.0.app, |kept| kept.entry(peer.to_string()).or_default().chosen = chosen.tidy());
        // Only now, since one that was just cropped belongs to no phone until it is chosen.
        self.0.known.tidy_pictures(&self.0.app);
        self.0.tell_peers();
        Ok(Value::Null)
    }
}

#[async_trait]
impl Feature for Devices {
    fn id(&self) -> &'static str {
        "devices"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "choose" => self.choose(body).await,
            "look" => picture::look(body).await,
            "crop" => match pictures(&self.0.app) {
                Ok(folder) => picture::crop(folder, body).await,
                Err(err) => Err(err),
            },
            _ => return None,
        })
    }

    /// Each time, as a foldable says more once it is open, and an update may know more.
    fn connected(&self, session: &Session) {
        let (phone, session) = (self.0.clone(), session.clone());
        async_runtime::spawn(async move {
            let said = match session.call("system", "about", json!({})).await {
                Ok(mut about) => serde_json::from_value::<Said>(about["look"].take()),
                Err(err) => return tracing::debug!("what the phone is: {err:#}"),
            };
            match said {
                Ok(said) => {
                    if phone.known.change(&phone.app, |kept| kept.entry(session.peer().to_string()).or_default().said = Some(said)) {
                        phone.tell_peers();
                    }
                }
                Err(err) => tracing::warn!("what the phone says of itself: {err}"),
            }
        });
    }

    fn replaced(&self, old: &PeerId, new: &Peer) {
        self.0.known.change(&self.0.app, |kept| hand_over(kept, old, &new.id));
    }
}

/// Answers the phones that ask what this computer is.
pub struct ThisComputer;

#[async_trait]
impl Feature for ThisComputer {
    fn id(&self) -> &'static str {
        "system"
    }

    async fn answer(&self, _peer: &PeerId, method: &str, _body: &Value) -> Option<Result<Value>> {
        match method {
            "about" => Some(computer::about().and_then(|about| Ok(serde_json::to_value(about)?))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use orither_link::{Device, DeviceKind};

    use super::*;

    #[test]
    fn what_a_phone_says_is_read_and_goes_to_the_window_as_it_is() {
        let look = json!({
            "maker": "Xiaomi", "brand": "POCO", "model": "POCO F7", "code": "25053PC47G", "form": "phone",
            "screen": { "width": 1280, "height": 2772, "mm": [68.5, 148.25], "corner": 130.0, "cut": { "kind": "hole", "x": 604.0, "y": 52.0, "width": 72.0, "height": 72.0 } },
        });
        let said: Said = serde_json::from_value(look.clone()).unwrap();
        assert_eq!(serde_json::to_value(&said).unwrap(), look);
        // An old phone without a cut-out, whose screen says no measures, with an app that says no code.
        let old = json!({ "maker": "", "brand": "", "model": "", "form": "tablet", "screen": { "width": 1, "height": 1, "mm": null, "corner": 0.0, "cut": null } });
        assert!(serde_json::from_value::<Said>(old).is_ok());
        assert!(serde_json::from_value::<Said>(Value::Null).is_err());
    }

    #[test]
    fn a_choice_that_says_nothing_is_none() {
        let chosen = |given: Value| serde_json::from_value::<Chosen>(given).unwrap().tidy();
        assert_eq!(chosen(json!({ "name": "  \n ", "brand": "", "model": null })), Chosen::default());
        let long = chosen(json!({ "name": format!("Work\tphone {}", "x".repeat(300)) })).name.unwrap();
        assert!(long.starts_with("Work phone x") && long.chars().count() == LONGEST);
        assert_eq!(serde_json::to_value(chosen(json!({ "brand": "Nothing", "colour": "blue" }))).unwrap(), json!({ "brand": "Nothing", "colour": "blue" }));
    }

    #[test]
    fn a_choice_goes_over_to_a_phones_new_link() {
        let [old, new] = ["d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"];
        let said = |model: &str| Some(Said { maker: "Xiaomi".into(), brand: "POCO".into(), model: model.into(), code: String::new(), form: Form::Phone, screen: None });
        let chosen = Chosen { name: Some("Work".into()), ..Chosen::default() };
        let mut kept = HashMap::from([
            (old.to_owned(), Kept { said: said("POCO F7"), chosen: chosen.clone() }),
            (new.to_owned(), Kept { said: said("POCO F7 Pro"), chosen: Chosen::default() }),
        ]);
        hand_over(&mut kept, &old.parse().unwrap(), &new.parse().unwrap());
        assert_eq!(kept, HashMap::from([(new.to_owned(), Kept { said: said("POCO F7 Pro"), chosen })]));
    }

    #[test]
    fn a_phone_goes_by_its_name_here_everywhere() {
        let id = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let device = Device { name: "POCO F7".into(), kind: DeviceKind::Phone };
        let status = PeerStatus { peer: Peer { id: id.parse().unwrap(), device, paired_at: 0 }, online: false, route: None };
        let known = Known(Arc::default());
        assert_eq!(known.named(vec![status.clone()])[0].peer.device.name, "POCO F7");
        known.0.lock().unwrap().insert(id.into(), Kept { chosen: Chosen { name: Some("Work".into()), ..Chosen::default() }, ..Kept::default() });
        assert_eq!(known.named(vec![status])[0].peer.device.name, "Work");
    }
}
