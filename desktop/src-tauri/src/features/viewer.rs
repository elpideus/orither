//! Shows the phone's files in the window: where the page's player finds a sound or a video that
//! stays on the phone.

use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Feature, Phone};
use crate::{afar, media::Asked};

#[derive(Deserialize)]
struct Play {
    feature: String,
    method: String,
    body: Value,
    #[cfg_attr(windows, expect(dead_code, reason = "WebView2 looks for itself"))]
    mime: Option<String>,
    peer: Option<String>,
}

pub struct Viewer {
    phone: Phone,
}

impl Viewer {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        Arc::new(Self { phone })
    }

    /// Where the page plays a file from until it says `stop`: an address of its own on Linux, and on
    /// Windows the one that the page knows already (`media.rs`). It says too whether another codec in the
    /// system would help, as anywhere but in an AppImage, which has its own, and on Windows, where WebView2
    /// may leave HEVC to others though the codec is there. Fails with why the phone does not send it.
    async fn play(&self, wanted: Play) -> Result<Value> {
        let Play { feature, method, body, peer, .. } = &wanted;
        afar::forget();
        let asked = Asked { feature, method, body: body.clone(), peer: peer.clone() };
        let file = afar::find(&self.phone.app, &asked).await?;
        #[cfg(target_os = "linux")]
        {
            use tauri::Manager as _;
            let playing = self.phone.app.state::<Arc<crate::playing::Playing>>();
            let (size, systems) = (file.length(), std::env::var_os("APPDIR").is_none());
            Ok(json!({ "address": playing.open_afar(file, wanted.mime)?, "size": size, "systems": systems }))
        }
        #[cfg(not(target_os = "linux"))]
        {
            Ok(json!({ "address": null, "size": file.length(), "systems": false }))
        }
    }

    /// The page is done with an address, or says up to which byte the player needs it. WebView2 asks for
    /// no more than it needs by itself.
    fn told(&self, address: &str, reach: Option<u64>) {
        #[cfg(target_os = "linux")]
        {
            use tauri::Manager as _;
            let playing = self.phone.app.state::<Arc<crate::playing::Playing>>();
            match reach {
                Some(byte) => playing.reach(address, byte),
                None => playing.close(address),
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (address, reach);
    }
}

#[async_trait]
impl Feature for Viewer {
    fn id(&self) -> &'static str {
        "viewer"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "play" => self.play(serde_json::from_value(body.clone()).ok()?).await,
            "reach" | "stop" => {
                self.told(body["address"].as_str().unwrap_or_default(), body["byte"].as_u64());
                Ok(Value::Null)
            }
            _ => return None,
        })
    }
}
