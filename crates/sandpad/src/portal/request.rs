//! Translate private request handles to per-call host handles. Only the
//! original private connection can cancel a request or receive its result.

use super::host::{Host, Peer};
use super::screenshot::View;
use super::{screencast, Grants};
use super::{Application, Error, Launches, DESTINATION, OBJECT};
use crate::util::warn;
use futures_lite::StreamExt;
use std::collections::HashMap;
use std::os::fd::AsFd;
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex, RwLock};
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Message, MessageStream};

/// The only supported capture interface for a picker grant.
const SCREENSHOT: &str = "org.freedesktop.portal.Screenshot";
/// Responses and Close are scoped to a request object.
const REQUEST: &str = "org.freedesktop.portal.Request";
/// Apps use this portal error to distinguish policy from host failures.
pub(super) const DENIED: &str = "org.freedesktop.portal.Error.NotAllowed";
/// A failed host handshake leaves the local endpoint usable.
pub(super) const FAILED: &str = "org.freedesktop.portal.Error.Failed";
/// Version 2 introduced PickColor.
const VERSION: u32 = 2;
/// A non-cancellation failure in the portal Response protocol.
pub(super) const FAILURE: u32 = 2;
/// Bound concurrent dialogs and their associated bus subscriptions.
pub(super) const MAX_REQUESTS: usize = 32;

pub(super) type Options = HashMap<String, OwnedValue>;
pub(super) type Key = (String, String);

pub(super) type Pending = HashMap<Key, oneshot::Sender<()>>;

pub(super) struct Requests {
    colorpick: bool,
    casts: Option<screencast::Sessions>,
    bus: Connection,
    host: Arc<Mutex<Host>>,
    pending: Pending,
    files: Option<Arc<View>>,
}

pub(super) async fn watch_names(bus: &Connection, name: Option<&str>) -> Result<(), Error> {
    let rule = zbus::MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?;
    let rule = match name {
        Some(name) => rule.arg(0, name)?,
        None => rule,
    }
    .build();
    DBusProxy::new(bus).await?.add_match_rule(rule).await?;
    Ok(())
}

pub(super) fn ownership_change(message: &Message) -> Option<(String, String, String)> {
    let header = message.header();
    if message.message_type() == Type::Signal
        && header.sender()?.as_str() == "org.freedesktop.DBus"
        && header.interface()?.as_str() == "org.freedesktop.DBus"
        && header.member()?.as_str() == "NameOwnerChanged"
    {
        return message.body().deserialize().ok();
    }
    None
}

impl Requests {
    pub(super) async fn new(
        bus: Connection,
        grants: &Grants,
        files: Option<View>,
    ) -> Result<Self, Error> {
        watch_names(&bus, None).await?;
        let host = Arc::default();
        let casts = grants
            .screencast
            .then(|| screencast::Sessions::new(bus.clone(), Arc::clone(&host), grants.persistent));
        Ok(Self {
            colorpick: grants.colorpick,
            casts,
            bus,
            host,
            pending: HashMap::new(),
            files: files.map(Arc::new),
        })
    }

    pub(super) async fn dispatch(
        &mut self,
        message: Message,
        launches: &RwLock<Launches>,
    ) -> Result<(), Error> {
        self.pending.retain(|_, cancel| !cancel.is_closed());
        if let Some((name, old, new)) = ownership_change(&message) {
            if name == old && new.is_empty() {
                self.pending.retain(|(sender, _), _| sender != &name);
                if let Some(casts) = &mut self.casts {
                    casts.disconnect(&name);
                }
            }
            return Ok(());
        }
        if message.message_type() != Type::MethodCall {
            return Ok(());
        }
        let header = message.header();
        let Some(sender) = header.sender() else {
            return Ok(());
        };
        let path = header
            .path()
            .map(|value| value.as_str())
            .unwrap_or_default();
        let interface = header
            .interface()
            .map(|value| value.as_str())
            .unwrap_or_default();
        let member = header
            .member()
            .map(|value| value.as_str())
            .unwrap_or_default();
        let denied = || {
            self.bus
                .reply_error(&header, DENIED, &"Not allowed by sandpad")
        };
        if !message.data().fds().is_empty() {
            return Ok(denied().await?);
        }
        if (interface, member) == (REQUEST, "Close") && message.body().deserialize::<()>().is_ok() {
            if self
                .pending
                .remove(&(sender.to_string(), path.to_owned()))
                .is_some()
            {
                return Ok(self.bus.reply(&header, &()).await?);
            }
            return Ok(denied().await?);
        }
        if (interface, member) == (screencast::SESSION, "Close")
            && message.body().deserialize::<()>().is_ok()
            && self
                .casts
                .as_mut()
                .is_some_and(|casts| casts.close(sender.as_str(), path))
        {
            return Ok(self.bus.reply(&header, &()).await?);
        }
        if path != OBJECT {
            return Ok(denied().await?);
        }
        if let Some(casts) = &mut self.casts {
            if casts
                .dispatch(&message, interface, member, launches, &mut self.pending)
                .await?
            {
                return Ok(());
            }
        }
        match (interface, member) {
            ("org.freedesktop.DBus.Properties", "Get")
                if self.colorpick
                    && matches!(
                        message.body().deserialize::<(&str, &str)>(),
                        Ok((SCREENSHOT, "version"))
                    ) =>
            {
                return Ok(self.bus.reply(&header, &Value::from(VERSION)).await?);
            }
            ("org.freedesktop.DBus.Properties", "GetAll")
                if self.colorpick
                    && matches!(message.body().deserialize::<&str>(), Ok(SCREENSHOT)) =>
            {
                return Ok(self
                    .bus
                    .reply(&header, &HashMap::from([("version", Value::from(VERSION))]))
                    .await?);
            }
            ("org.freedesktop.DBus.Introspectable", "Introspect")
                if message.body().deserialize::<()>().is_ok() =>
            {
                let mut xml = String::from("<node>\n");
                if self.colorpick {
                    xml.push_str(if self.files.is_some() {
                        include_str!("screenshot.xml")
                    } else {
                        include_str!("picker.xml")
                    });
                }
                if self.casts.is_some() {
                    xml.push_str(include_str!("screencast.xml"));
                }
                xml.push_str("</node>");
                return Ok(self.bus.reply(&header, &xml).await?);
            }
            (SCREENSHOT, "PickColor" | "Screenshot") if self.colorpick => (),
            _ => return Ok(denied().await?),
        }
        let Ok((parent, mut options)) = message.body().deserialize::<(String, Options)>() else {
            return Ok(denied().await?);
        };
        let Some(capture) = Capture::parse(member, &mut options, self.files.as_ref()) else {
            return Ok(denied().await?);
        };
        let Some(token) = take_token(&mut options, "handle_token")? else {
            return Ok(denied().await?);
        };
        let path = handle(sender.as_str(), &token);
        let key = (sender.to_string(), path.clone());
        if !options.is_empty()
            || self.pending.contains_key(&key)
            || self.pending.len() >= MAX_REQUESTS
        {
            return Ok(denied().await?);
        }
        let Some(app) = caller(&self.bus, &message, launches).await? else {
            return Ok(denied().await?);
        };
        let (cancel, closed) = oneshot::channel();
        self.pending.insert(key, cancel);
        let request = CaptureRequest {
            capture,
            bus: self.bus.clone(),
            host: self.host.clone(),
            app,
            path,
            parent,
        };
        tokio::spawn(async move {
            if let Err(error) = request.run(message, closed).await {
                warn(format!("portal capture: {error}"));
            }
        });
        Ok(())
    }
}

pub(super) async fn caller(
    bus: &Connection,
    message: &Message,
    launches: &RwLock<Launches>,
) -> Result<Option<Application>, Error> {
    let header = message.header();
    let sender = header.sender().ok_or(Error::Peer)?;
    application(bus, sender, launches).await
}

pub(super) async fn application(
    bus: &Connection,
    owner: &zbus::names::UniqueName<'_>,
    launches: &RwLock<Launches>,
) -> Result<Option<Application>, Error> {
    let Ok(credentials) = DBusProxy::new(bus)
        .await?
        .get_connection_credentials(owner.clone().into())
        .await
    else {
        return Ok(None);
    };
    Ok(launches
        .read()
        .await
        .identify(credentials.process_fd().map(AsFd::as_fd))
        .ok()
        .cloned())
}

pub(super) fn take_token(options: &mut Options, key: &str) -> Result<Option<String>, Error> {
    match options.remove(key) {
        None => Ok(Some(nonce()?)),
        Some(value) => Ok(String::try_from(value).ok().filter(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })),
    }
}

pub(super) fn nonce() -> Result<String, Error> {
    Ok(std::fs::read_to_string("/proc/sys/kernel/random/uuid")?
        .trim()
        .replace('-', ""))
}

pub(super) fn handle(sender: &str, token: &str) -> String {
    object_path("request", sender, token)
}

pub(super) fn object_path(kind: &str, sender: &str, token: &str) -> String {
    let name = sender.trim_start_matches(':').replace('.', "_");
    format!("{OBJECT}/{kind}/{name}/{token}")
}

enum Capture {
    Color,
    Screenshot {
        files: Arc<View>,
        interactive: Option<bool>,
        modal: Option<bool>,
    },
}

impl Capture {
    fn parse(member: &str, options: &mut Options, files: Option<&Arc<View>>) -> Option<Self> {
        if member == "PickColor" {
            return Some(Self::Color);
        }
        let files = files?.clone();
        let interactive = options
            .remove("interactive")
            .map(bool::try_from)
            .transpose()
            .ok()?;
        if !files.permits(interactive.unwrap_or(false)) {
            return None;
        }
        let modal = options
            .remove("modal")
            .map(bool::try_from)
            .transpose()
            .ok()?;
        Some(Self::Screenshot {
            files,
            interactive,
            modal,
        })
    }

    fn method(&self, options: &mut HashMap<&str, Value<'_>>) -> &'static str {
        match self {
            Self::Color => "PickColor",
            Self::Screenshot {
                interactive, modal, ..
            } => {
                if let Some(value) = interactive {
                    options.insert("interactive", Value::from(*value));
                }
                if let Some(value) = modal {
                    options.insert("modal", Value::from(*value));
                }
                "Screenshot"
            }
        }
    }

    async fn result(&self, mut results: Options) -> Result<Options, Error> {
        if let Self::Screenshot { files, .. } = self {
            let uri = String::try_from(results.remove("uri").ok_or(Error::Response)?)
                .map_err(|_| Error::Response)?;
            let files = files.clone();
            // Dropping the response future also cancels a copy already
            // queued on a blocking worker, before its atomic publication.
            let (active, guard) = oneshot::channel::<()>();
            let local =
                tokio::task::spawn_blocking(move || files.translate(&uri, || active.is_closed()))
                    .await??;
            drop(guard);
            let value = OwnedValue::try_from(Value::from(local)).map_err(|_| Error::Response)?;
            return Ok(HashMap::from([("uri".into(), value)]));
        }
        let color = results.remove("color").ok_or(Error::Response)?;
        let (r, g, b) = <(f64, f64, f64)>::try_from(color).map_err(|_| Error::Response)?;
        if ![r, g, b].iter().all(|value| (0.0..=1.0).contains(value)) {
            return Err(Error::Response);
        }
        let value = OwnedValue::try_from(Value::from((r, g, b))).map_err(|_| Error::Response)?;
        Ok(HashMap::from([("color".into(), value)]))
    }
}

struct CaptureRequest {
    capture: Capture,
    bus: Connection,
    host: Arc<Mutex<Host>>,
    app: Application,
    path: String,
    parent: String,
}

pub(super) struct Dialog {
    peer: Peer,
    path: OwnedObjectPath,
    messages: MessageStream,
}

impl CaptureRequest {
    async fn open(&self) -> Result<Dialog, Error> {
        let peer = self.host.lock().await.peer(&self.app).await?;
        // A fast portal can signal before its method reply arrives.
        let messages = MessageStream::from(&peer.bus);
        let token = nonce()?;
        let mut options = HashMap::from([("handle_token", Value::from(token.as_str()))]);
        let method = self.capture.method(&mut options);
        let result = peer
            .bus
            .call_method(
                Some(&peer.owner),
                OBJECT,
                Some(SCREENSHOT),
                method,
                &(&self.parent, options),
            )
            .await?;
        Dialog::from_reply(peer, messages, result, &token)
    }

    async fn run(self, message: Message, closed: oneshot::Receiver<()>) -> Result<(), Error> {
        let header = message.header();
        let sender = header.sender().ok_or(Error::Peer)?;
        let mut dialog = match super::bounded(self.open()).await {
            Ok(dialog) => dialog,
            Err(error) => {
                self.bus
                    .reply_error(&header, FAILED, &error.to_string())
                    .await?;
                return Err(error);
            }
        };
        let local = OwnedObjectPath::try_from(self.path.as_str()).map_err(|_| Error::Response)?;
        if let Err(error) = self.bus.reply(&header, &local).await {
            dialog.close().await?;
            return Err(error.into());
        }
        let (status, result) = tokio::select! {
            biased;
            _ = closed => return dialog.close().await,
            response = dialog.response(&self.capture) => match response {
                Ok(response) => response,
                Err(error) => {
                    warn(format!("portal response: {error}"));
                    (FAILURE, Options::new())
                }
            }
        };
        self.bus
            .emit_signal(
                Some(sender.as_str()),
                local,
                REQUEST,
                "Response",
                &(status, result),
            )
            .await?;
        Ok(())
    }
}

impl Dialog {
    pub(super) fn from_reply(
        peer: Peer,
        messages: MessageStream,
        result: Message,
        token: &str,
    ) -> Result<Self, Error> {
        super::host::peer_reply(&result, &peer.owner)?;
        let path: OwnedObjectPath = result.body().deserialize()?;
        let name = peer.bus.unique_name().ok_or(Error::Peer)?;
        if path.as_str() != handle(name.as_str(), token) {
            return Err(Error::Response);
        }
        Ok(Self {
            peer,
            path,
            messages,
        })
    }

    pub(super) async fn close(self) -> Result<(), Error> {
        self.peer
            .bus
            .call_method(
                Some(&self.peer.owner),
                self.path,
                Some(REQUEST),
                "Close",
                &(),
            )
            .await?;
        Ok(())
    }

    async fn response(&mut self, capture: &Capture) -> Result<(u32, Options), Error> {
        let (status, results) = self.receive().await?;
        if status == 0 {
            Ok((status, capture.result(results).await?))
        } else {
            Ok((status, results))
        }
    }

    pub(super) async fn receive(&mut self) -> Result<(u32, Options), Error> {
        while let Some(message) = self.messages.next().await {
            let message = message?;
            if let Some((name, old, _new)) = ownership_change(&message) {
                if name == DESTINATION && old == self.peer.owner.as_str() {
                    return Err(Error::Disconnected);
                }
            }
            let header = message.header();
            if message.message_type() != Type::Signal
                || header.sender().map(|value| value.as_str()) != Some(self.peer.owner.as_str())
                || header.destination().map(|value| value.as_str())
                    != self.peer.bus.unique_name().map(|value| value.as_str())
                || header.path().map(|value| value.as_str()) != Some(self.path.as_str())
                || header.interface().map(|value| value.as_str()) != Some(REQUEST)
                || header.member().map(|value| value.as_str()) != Some("Response")
            {
                continue;
            }
            if !message.data().fds().is_empty() {
                return Err(Error::Response);
            }
            let (status, results) = message.body().deserialize::<(u32, Options)>()?;
            if status != 0 {
                return Ok((status.min(FAILURE), Options::new()));
            }
            return Ok((0, results));
        }
        Err(Error::Disconnected)
    }
}
