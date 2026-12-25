//! The host-facing subset of MPRIS. Only the registration task can reach
//! the private bus, so retiring it cancels control of that player.

use super::State;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, watch};
use zbus::fdo;
use zbus::message::Header;
use zbus::zvariant::{OwnedValue, Signature};

pub(super) struct Sandbox(pub Arc<str>);

pub(super) struct Desktop(pub String);

// zbus generates static introspection XML. Only an attributed player
// advertises the optional DesktopEntry property.
macro_rules! root {
    ($root:ident $(, $property:item)?) => {
        #[zbus::interface(name = "org.mpris.MediaPlayer2", spawn = false)]
        impl $root {
            #[zbus(property)]
            fn identity(&self) -> &str {
                &self.0
            }

            $($property)?

            #[zbus(property)]
            fn can_quit(&self) -> bool {
                false
            }

            #[zbus(property)]
            fn can_raise(&self) -> bool {
                false
            }

            #[zbus(property)]
            fn has_track_list(&self) -> bool {
                false
            }

            #[zbus(property, name = "SupportedUriSchemes")]
            fn supported_uri_schemes(&self) -> Vec<String> {
                Vec::new()
            }

            #[zbus(property)]
            fn supported_mime_types(&self) -> Vec<String> {
                Vec::new()
            }
        }
    };
}

root!(Sandbox);

root! {
    Desktop,
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        &self.0
    }
}

pub(super) struct Player {
    pub current: watch::Receiver<State>,
    pub send: mpsc::Sender<Command>,
}

pub(super) struct Command {
    pub method: &'static str,
    pub reply: oneshot::Sender<bool>,
}

impl Player {
    async fn control(&self, header: Header<'_>, method: &'static str) -> fdo::Result<()> {
        if header.signature() != &Signature::Unit
            || header.primary().body_len() != 0
            || header.unix_fds().unwrap_or_default() != 0
        {
            return Err(fdo::Error::InvalidArgs("Expected no arguments".into()));
        }
        let state = *self.current.borrow();
        let available = match method {
            "Play" => state.play,
            "Pause" => state.pause,
            "PlayPause" => state.pause && (state.status == "Playing" || state.play),
            _ => false,
        };
        if !available {
            return Err(fdo::Error::NotSupported("Control unavailable".into()));
        }
        let (reply, result) = oneshot::channel();
        if self.send.try_send(Command { method, reply }).is_ok() && matches!(result.await, Ok(true))
        {
            Ok(())
        } else {
            Err(fdo::Error::Failed("Playback command failed".into()))
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player", spawn = false)]
impl Player {
    async fn play(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.control(header, "Play").await
    }

    async fn pause(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.control(header, "Pause").await
    }

    async fn play_pause(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.control(header, "PlayPause").await
    }

    #[zbus(property)]
    fn playback_status(&self) -> &'static str {
        self.current.borrow().status
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        self.current.borrow().control
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.current.borrow().play
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.current.borrow().pause
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        HashMap::new()
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        0
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
}
