//! The computer's own monitors, for a phone to look at: a remote desktop session of every
//! monitor the person picked in the desktop's dialog, with the pointer drawn into the
//! pictures, one stream each. The phone shows one at a time and asks for another when the
//! person picks it, and the pointer moves onto it ([`Screens::point_at`]); typing and the
//! trackpad go through the `input` feature's own session.
//!
//! The portal is blocking, and lives on a thread of its own that takes orders, as the
//! monitor's does.

use std::{
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

use anyhow::{Result, anyhow};

use crate::{
    portal::{Portal, ScreenOptions, Stream},
    session::{Picture, Video},
};

pub struct Options {
    pub app_id: Option<String>,
    pub restore_token: Option<String>,
    /// How long the desktop's dialog may wait for the person.
    pub answer_within: Duration,
}

/// One of the computer's monitors, as the desktop describes it.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    /// The output's name, such as `DP-1`, where the desktop gives it.
    pub name: Option<String>,
    /// Where it is on the desk, in the desktop's own units.
    pub position: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
}

impl From<&Stream> for Screen {
    fn from(stream: &Stream) -> Self {
        Self { name: stream.mapping_id.clone(), position: stream.position, size: stream.size }
    }
}

enum Order {
    Video(usize, Picture, Sender<Result<Video>>),
    /// Puts the pointer in the middle of a screen.
    PointAt(usize),
    Close,
}

/// An open session. Dropping it ends it, and the desktop stops sharing.
pub struct Screens {
    orders: Sender<Order>,
    /// Left to right, then top to bottom.
    pub screens: Vec<Screen>,
    /// Save it: the next open uses it to skip the dialog, once.
    pub restore_token: Option<String>,
}

impl Screens {
    /// Asks the desktop to share its monitors, which takes the person's answer the first time.
    pub fn open(options: Options) -> Result<Self> {
        let (orders, taken) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        thread::Builder::new().name("screens".into()).spawn(move || {
            let mut portal = match Portal::connect(options.app_id.as_deref()) {
                Ok(portal) => portal,
                Err(err) => return drop(tell.send(Err(err))),
            };
            let asked = ScreenOptions { restore_token: options.restore_token.as_deref(), answer_within: options.answer_within };
            let started = match portal.start_screens(&asked) {
                Ok(started) => started,
                Err(err) => return drop(tell.send(Err(err))),
            };
            let screens = started.streams.iter().map(Screen::from).collect();
            let _ = tell.send(Ok((screens, started.restore_token.clone())));
            while let Ok(order) = taken.recv() {
                match order {
                    Order::Video(index, picture, reply) => {
                        let video = match started.streams.get(index) {
                            Some(stream) => portal
                                .pipewire(&started.session)
                                .and_then(|fd| Video::start(fd, stream.node, stream.serial, picture)),
                            None => Err(anyhow!("there is no screen {}", index + 1)),
                        };
                        let _ = reply.send(video);
                    }
                    Order::PointAt(index) => {
                        let Some(stream) = started.streams.get(index) else { continue };
                        let (width, height) = stream.size.unwrap_or((2, 2));
                        let middle = (f64::from(width) / 2.0, f64::from(height) / 2.0);
                        if let Err(err) = portal.point_at(&started.session, stream.node, middle.0, middle.1) {
                            tracing::debug!("moving the pointer to screen {}: {err:#}", index + 1);
                        }
                    }
                    Order::Close => break,
                }
            }
            portal.close(&started.session);
        })?;
        let (screens, restore_token) = told.recv().map_err(|_| anyhow!("the screens' thread ended"))??;
        Ok(Self { orders, screens, restore_token })
    }

    /// Puts the pointer in the middle of screen `index` (from 0), so that the trackpad moves it
    /// where the phone looks.
    pub fn point_at(&self, index: usize) {
        let _ = self.orders.send(Order::PointAt(index));
    }

    /// Starts the pictures of screen `index` (from 0), at its own size when `picture` asks for
    /// none.
    pub fn video(&self, index: usize, picture: Picture) -> Result<Video> {
        let (reply, answer) = mpsc::channel();
        self.orders.send(Order::Video(index, picture, reply)).map_err(|_| anyhow!("the screens are closed"))?;
        answer.recv().map_err(|_| anyhow!("the screens are closed"))?
    }
}

impl Drop for Screens {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Close);
    }
}
