//! One worker per private session. A private connection owns the live
//! session, while its application's host peer owns the restoration tokens.

use super::host::{peer_reply, Host, Peer};
use super::request::{self, Dialog, Key, Options, Pending, DENIED, FAILED, FAILURE, MAX_REQUESTS};
use super::{bounded, Application, Error, Launches, DESTINATION, OBJECT};
use crate::util::warn;
use futures_lite::StreamExt;
use rustix::net::{sockopt, AddressFamily, SocketType};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, Mutex, RwLock, Semaphore};
use zbus::message::Type;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Str, Value};
use zbus::{Connection, Message, MessageStream};

/// All clients use the desktop portal's screen sharing interface.
const CAST: &str = "org.freedesktop.portal.ScreenCast";
/// Each session has a separate Close method and Closed signal.
pub(super) const SESSION: &str = "org.freedesktop.portal.Session";
/// A private object has the same response contract as a host request.
const REQUEST: &str = "org.freedesktop.portal.Request";
/// Only the three public ScreenCast properties are forwarded.
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Version 6 adds PipeWire serials to the stream dictionary.
const MAX_VERSION: u32 = 6;
/// Portal mode 2 requests restoration across application restarts.
const PERSISTENT: u32 = 2;

pub(super) struct Sessions {
    bus: Connection,
    host: Arc<Mutex<Host>>,
    persistent: bool,
    active: HashMap<Key, Client>,
    reads: Arc<Semaphore>,
}

struct Client {
    commands: mpsc::Sender<Call>,
    // Dropping this sender also interrupts a selection dialog.
    _stop: oneshot::Sender<()>,
}

struct Call {
    message: Message,
    action: Action,
    request: Option<Ticket>,
}

struct Ticket {
    path: OwnedObjectPath,
    cancelled: oneshot::Receiver<()>,
}

enum Action {
    Create,
    Select(Options),
    Start(String),
    Open,
}

impl Sessions {
    pub(super) fn new(bus: Connection, host: Arc<Mutex<Host>>, persistent: bool) -> Self {
        Self {
            bus,
            host,
            persistent,
            active: HashMap::new(),
            reads: Arc::new(Semaphore::new(MAX_REQUESTS)),
        }
    }

    pub(super) fn disconnect(&mut self, sender: &str) {
        self.active.retain(|(owner, _), _| owner != sender);
    }

    pub(super) fn close(&mut self, sender: &str, path: &str) -> bool {
        self.active
            .remove(&(sender.into(), path.into()))
            .is_some_and(|client| !client.commands.is_closed())
    }

    /// False leaves the caller to handle other interfaces or deny the call.
    pub(super) async fn dispatch(
        &mut self,
        message: &Message,
        interface: &str,
        member: &str,
        launches: &RwLock<Launches>,
        pending: &mut Pending,
    ) -> Result<bool, Error> {
        if interface == PROPERTIES {
            return self.properties(message, member, launches).await;
        }
        if interface != CAST {
            return Ok(false);
        }
        let header = message.header();
        let sender = header.sender().ok_or(Error::Peer)?.as_str();
        let Some((path, action, mut options)) = parse(message, member, sender)? else {
            return Ok(false);
        };
        let key = (sender.to_owned(), path.clone());
        self.active.retain(|_, client| !client.commands.is_closed());
        let create = matches!(action, Action::Create);
        if create && (self.active.contains_key(&key) || self.active.len() >= MAX_REQUESTS) {
            return Ok(false);
        }
        if !create && !self.active.contains_key(&key) {
            return Ok(false);
        }
        let request = if matches!(action, Action::Open) {
            if !options.is_empty() {
                return Ok(false);
            }
            None
        } else {
            let Some(token) = request::take_token(&mut options, "handle_token")? else {
                return Ok(false);
            };
            let local = request::handle(sender, &token);
            let request_key = (sender.to_owned(), local.clone());
            if !options.is_empty()
                || pending.len() >= MAX_REQUESTS
                || pending.contains_key(&request_key)
            {
                return Ok(false);
            }
            let path = OwnedObjectPath::try_from(local).map_err(|_| Error::Response)?;
            let (cancel, cancelled) = oneshot::channel();
            pending.insert(request_key, cancel);
            Some(Ticket { path, cancelled })
        };
        let call = Call {
            message: message.clone(),
            action,
            request,
        };
        if !create {
            return Ok(self
                .active
                .get(&key)
                .is_some_and(|client| client.commands.try_send(call).is_ok()));
        }
        let Some(app) = request::caller(&self.bus, message, launches).await? else {
            return Ok(false);
        };
        let (commands, queue) = mpsc::channel(1);
        let (stop, shutdown) = oneshot::channel();
        self.active.insert(
            key,
            Client {
                commands,
                _stop: stop,
            },
        );
        let bus = self.bus.clone();
        let host = self.host.clone();
        let persistent = self.persistent;
        let owner = sender.to_owned();
        tokio::spawn(async move {
            let setup = async {
                let peer = host.lock().await.peer(&app).await?;
                Session::new(bus.clone(), peer, owner, path, persistent)
            };
            let session = match bounded(setup).await {
                Ok(session) => session,
                Err(error) => {
                    failed(&bus, &call.message, &error).await;
                    return;
                }
            };
            if let Err(error) = session.serve(call, queue, shutdown).await {
                warn(format!("screencast: {error}"));
            }
        });
        Ok(true)
    }

    async fn properties(
        &self,
        message: &Message,
        member: &str,
        launches: &RwLock<Launches>,
    ) -> Result<bool, Error> {
        let name = match member {
            "Get" => match message.body().deserialize::<(&str, &str)>() {
                Ok((CAST, key @ ("version" | "AvailableCursorModes" | "AvailableSourceTypes"))) => {
                    Some(key.to_owned())
                }
                _ => return Ok(false),
            },
            "GetAll" if matches!(message.body().deserialize::<&str>(), Ok(CAST)) => None,
            _ => return Ok(false),
        };
        let Ok(permit) = self.reads.clone().try_acquire_owned() else {
            return Ok(false);
        };
        let Some(app) = request::caller(&self.bus, message, launches).await? else {
            return Ok(false);
        };
        let host = self.host.clone();
        let bus = self.bus.clone();
        let message = message.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let response = bounded(read_properties(&host, &app)).await;
            let header = message.header();
            let reply = match response {
                Ok(properties) => match name {
                    Some(name) => match properties.get(&name) {
                        Some(value) => bus.reply(&header, value).await,
                        None => {
                            bus.reply_error(
                                &header,
                                "org.freedesktop.DBus.Error.UnknownProperty",
                                &name,
                            )
                            .await
                        }
                    },
                    None => bus.reply(&header, &properties).await,
                },
                Err(error) => return failed(&bus, &message, &error).await,
            };
            if let Err(error) = reply {
                warn(format!("screencast properties: {error}"));
            }
        });
        Ok(true)
    }
}

async fn failed(bus: &Connection, message: &Message, error: &Error) {
    warn(format!("screencast: {error}"));
    if let Err(error) = bus
        .reply_error(&message.header(), FAILED, &error.to_string())
        .await
    {
        warn(format!("screencast error reply: {error}"));
    }
}

async fn read_properties(host: &Mutex<Host>, app: &Application) -> Result<Options, Error> {
    let peer = host.lock().await.peer(app).await?;
    let reply = peer
        .bus
        .call_method(Some(&peer.owner), OBJECT, Some(PROPERTIES), "GetAll", &CAST)
        .await?;
    peer_reply(&reply, &peer.owner)?;
    let mut properties = reply.body().deserialize::<Options>()?;
    properties.retain(|key, value| {
        matches!(
            key.as_str(),
            "version" | "AvailableCursorModes" | "AvailableSourceTypes"
        ) && u32::try_from(&*value).is_ok()
    });
    let version = properties.get_mut("version").ok_or(Error::Response)?;
    *version = OwnedValue::from(
        u32::try_from(&*version)
            .map_err(|_| Error::Response)?
            .min(MAX_VERSION),
    );
    Ok(properties)
}

fn parse(
    message: &Message,
    member: &str,
    sender: &str,
) -> Result<Option<(String, Action, Options)>, Error> {
    let body = message.body();
    let command = match member {
        "CreateSession" => {
            let Ok(mut options) = body.deserialize::<Options>() else {
                return Ok(None);
            };
            let Some(token) = request::take_token(&mut options, "session_handle_token")? else {
                return Ok(None);
            };
            (
                request::object_path("session", sender, &token),
                Action::Create,
                options,
            )
        }
        "SelectSources" => {
            let Ok((path, mut selection)) = body.deserialize::<(OwnedObjectPath, Options)>() else {
                return Ok(None);
            };
            let mut options = Options::new();
            if let Some(token) = selection.remove("handle_token") {
                options.insert("handle_token".into(), token);
            }
            if !selection.iter().all(|(key, value)| match key.as_str() {
                "types" | "cursor_mode" => u32::try_from(value).is_ok(),
                "multiple" => bool::try_from(value).is_ok(),
                "persist_mode" => u32::try_from(value).is_ok_and(|mode| mode <= PERSISTENT),
                "restore_token" => <&str>::try_from(value).is_ok(),
                _ => false,
            }) {
                return Ok(None);
            }
            (path.to_string(), Action::Select(selection), options)
        }
        "Start" => {
            let Ok((path, parent, options)) =
                body.deserialize::<(OwnedObjectPath, String, Options)>()
            else {
                return Ok(None);
            };
            (path.to_string(), Action::Start(parent), options)
        }
        "OpenPipeWireRemote" => {
            let Ok((path, options)) = body.deserialize::<(OwnedObjectPath, Options)>() else {
                return Ok(None);
            };
            (path.to_string(), Action::Open, options)
        }
        _ => return Ok(None),
    };
    Ok(Some(command))
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Creating,
    Created,
    Selected,
    Started,
}

struct Session {
    bus: Connection,
    peer: Peer,
    owner: String,
    local: String,
    remote: OwnedObjectPath,
    token: String,
    persistent: bool,
    requested_persistence: bool,
    stage: Stage,
}

enum End {
    Client,
    Host,
    Failed,
}

impl Session {
    fn new(
        bus: Connection,
        peer: Peer,
        owner: String,
        local: String,
        persistent: bool,
    ) -> Result<Self, Error> {
        let token = request::nonce()?;
        let name = peer.bus.unique_name().ok_or(Error::Peer)?;
        let remote =
            OwnedObjectPath::try_from(request::object_path("session", name.as_str(), &token))
                .map_err(|_| Error::Response)?;
        Ok(Self {
            bus,
            peer,
            owner,
            local,
            remote,
            token,
            persistent,
            requested_persistence: false,
            stage: Stage::Creating,
        })
    }

    async fn serve(
        mut self,
        first: Call,
        mut queue: mpsc::Receiver<Call>,
        mut stop: oneshot::Receiver<()>,
    ) -> Result<(), Error> {
        // Subscribe before CreateSession so an immediate Closed is visible.
        let mut events = MessageStream::from(&self.peer.bus);
        let mut next = first;
        let result = loop {
            if stop
                .try_recv()
                .is_err_and(|error| error == oneshot::error::TryRecvError::Closed)
            {
                break Ok(End::Client);
            }
            match self.execute(next, &mut events, &mut stop).await {
                Ok(None) => (),
                Ok(Some(reason)) => break Ok(reason),
                Err(error) => break Err(error),
            }
            next = tokio::select! {
                _ = &mut stop => break Ok(End::Client),
                _ = ended(&mut events, &self.peer, &self.remote) => break Ok(End::Host),
                call = queue.recv() => match call {
                    Some(call) => call,
                    None => break Ok(End::Client),
                }
            };
        };
        queue.close();
        while let Some(call) = queue.recv().await {
            if let Err(error) = self
                .bus
                .reply_error(&call.message.header(), DENIED, &"Screencast session closed")
                .await
            {
                warn(format!("screencast reply: {error}"));
            }
        }
        if !matches!(result, Ok(End::Host)) && !self.peer.bus.is_closed() {
            if let Err(error) = self
                .peer
                .bus
                .call_method(
                    Some(&self.peer.owner),
                    &self.remote,
                    Some(SESSION),
                    "Close",
                    &(),
                )
                .await
            {
                // Failed selection and cancellation can close a session on the host first.
                if !matches!(
                    error,
                    zbus::Error::MethodError(ref name, _, _)
                        if name.as_str() == "org.freedesktop.DBus.Error.UnknownObject"
                ) {
                    warn("could not close the host screencast session");
                }
            }
        }
        if self.stage != Stage::Creating && !matches!(result, Ok(End::Client)) {
            self.bus
                .emit_signal(
                    Some(self.owner.as_str()),
                    self.local.as_str(),
                    SESSION,
                    "Closed",
                    &Options::new(),
                )
                .await?;
        }
        result.map(|_| ())
    }

    async fn execute(
        &mut self,
        mut call: Call,
        events: &mut MessageStream,
        stop: &mut oneshot::Receiver<()>,
    ) -> Result<Option<End>, Error> {
        let header = call.message.header();
        let allowed = matches!(
            (self.stage, &call.action),
            (Stage::Creating, Action::Create)
                | (Stage::Created, Action::Select(_))
                | (Stage::Selected, Action::Start(_))
                | (Stage::Started, Action::Open)
        );
        if !allowed {
            self.bus
                .reply_error(&header, DENIED, &"Invalid screencast session state")
                .await?;
            return Ok(None);
        }
        let Some(mut ticket) = call.request else {
            match bounded(self.pipewire()).await {
                Ok(fd) => self.bus.reply(&header, &fd).await?,
                Err(error) => {
                    failed(&self.bus, &call.message, &error).await;
                    return Ok(Some(End::Failed));
                }
            }
            return Ok(None);
        };
        if let Action::Select(options) = &mut call.action {
            self.requested_persistence = selection(options, &self.peer, self.persistent).await;
        }
        let mut dialog = match bounded(self.open(call.action)).await {
            Ok(dialog) => dialog,
            Err(error) => {
                failed(&self.bus, &call.message, &error).await;
                return Ok(Some(End::Failed));
            }
        };
        self.bus.reply(&header, &ticket.path).await?;
        let (status, results, end) = tokio::select! {
            biased;
            _ = stop => {
                dialog.close().await?;
                return Ok(Some(End::Client));
            }
            _ = &mut ticket.cancelled => {
                dialog.close().await?;
                return Ok(Some(End::Failed));
            }
            // The picker can send a cancellation response and Closed
            // together. Preserve its cancellation status for the caller.
            reply = dialog.receive() => match reply {
                Ok((0, results)) => match self.advance(results).await {
                    Ok(filtered) => (0, filtered, None),
                    Err(error) => {
                        warn(format!("screencast response: {error}"));
                        (FAILURE, Options::new(), Some(End::Failed))
                    }
                },
                Ok((status, _)) => (status, Options::new(), Some(End::Failed)),
                Err(Error::Disconnected) => (FAILURE, Options::new(), Some(End::Host)),
                Err(error) => {
                    warn(format!("screencast request: {error}"));
                    (FAILURE, Options::new(), Some(End::Failed))
                }
            },
            _ = ended(events, &self.peer, &self.remote) => (FAILURE, Options::new(), Some(End::Host)),
        };
        self.bus
            .emit_signal(
                Some(self.owner.as_str()),
                ticket.path,
                REQUEST,
                "Response",
                &(status, results),
            )
            .await?;
        Ok(end)
    }

    async fn open(&self, action: Action) -> Result<Dialog, Error> {
        let peer = &self.peer;
        let messages = MessageStream::from(&peer.bus);
        let token = request::nonce()?;
        let mut options = Options::new();
        options.insert("handle_token".into(), Str::from(token.as_str()).into());
        let reply = match action {
            Action::Create => {
                options.insert(
                    "session_handle_token".into(),
                    Str::from(self.token.as_str()).into(),
                );
                peer.bus
                    .call_method(
                        Some(&peer.owner),
                        OBJECT,
                        Some(CAST),
                        "CreateSession",
                        &options,
                    )
                    .await?
            }
            Action::Select(selection) => {
                options.extend(selection);
                peer.bus
                    .call_method(
                        Some(&peer.owner),
                        OBJECT,
                        Some(CAST),
                        "SelectSources",
                        &(&self.remote, options),
                    )
                    .await?
            }
            Action::Start(parent) => {
                peer.bus
                    .call_method(
                        Some(&peer.owner),
                        OBJECT,
                        Some(CAST),
                        "Start",
                        &(&self.remote, parent, options),
                    )
                    .await?
            }
            Action::Open => return Err(Error::Response),
        };
        Dialog::from_reply(peer.clone(), messages, reply, &token)
    }

    async fn advance(&mut self, mut results: Options) -> Result<Options, Error> {
        let mut filtered = Options::new();
        match self.stage {
            Stage::Creating => {
                // The portal specifies a string here even though subsequent
                // methods take an object path.
                let path =
                    String::try_from(results.remove("session_handle").ok_or(Error::Response)?)
                        .map_err(|_| Error::Response)?;
                if path != self.remote.as_str() {
                    return Err(Error::Response);
                }
                filtered.insert(
                    "session_handle".into(),
                    Str::from(self.local.as_str()).into(),
                );
                self.stage = Stage::Created;
            }
            Stage::Created => self.stage = Stage::Selected,
            Stage::Selected => {
                let streams = results.remove("streams").ok_or(Error::Response)?;
                filtered.insert("streams".into(), filter_streams(streams)?);
                if self.requested_persistence {
                    if let Some(value) = results.remove("restore_token") {
                        let token = <&str>::try_from(&value).map_err(|_| Error::Response)?;
                        if !self.persistent {
                            self.peer.tokens.lock().await.insert(token.to_owned());
                        }
                        filtered.insert("restore_token".into(), value);
                    }
                }
                self.stage = Stage::Started;
            }
            Stage::Started => return Err(Error::Response),
        }
        Ok(filtered)
    }

    async fn pipewire(&self) -> Result<OwnedFd, Error> {
        let reply = self
            .peer
            .bus
            .call_method(
                Some(&self.peer.owner),
                OBJECT,
                Some(CAST),
                "OpenPipeWireRemote",
                &(&self.remote, Options::new()),
            )
            .await?;
        if reply.header().sender().map(|name| name.as_str()) != Some(self.peer.owner.as_str())
            || reply.data().fds().len() != 1
        {
            return Err(Error::Response);
        }
        let fd: OwnedFd = reply.body().deserialize()?;
        if sockopt::socket_type(&fd) != Ok(SocketType::STREAM)
            || sockopt::socket_domain(&fd) != Ok(AddressFamily::UNIX)
            || !matches!(rustix::net::getpeername(&fd), Ok(Some(_)))
        {
            return Err(Error::Response);
        }
        Ok(fd)
    }
}

/// Reserve by removing the single-use token before sending SelectSources.
/// Only a later successful Start can issue a replacement.
async fn selection(options: &mut Options, peer: &Peer, persistent: bool) -> bool {
    let mode = options
        .get("persist_mode")
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or_default();
    if !persistent {
        if mode == PERSISTENT {
            options.insert("persist_mode".into(), 1u32.into());
        }
        if let Some(value) = options.remove("restore_token") {
            if let Ok(token) = <&str>::try_from(&value) {
                if peer.tokens.lock().await.remove(token) {
                    options.insert("restore_token".into(), value);
                }
            }
        }
    }
    mode != 0
}

fn filter_streams(value: OwnedValue) -> Result<OwnedValue, Error> {
    let mut streams = Vec::<(u32, Options)>::try_from(value).map_err(|_| Error::Response)?;
    if streams.is_empty() {
        return Err(Error::Response);
    }
    for (_, properties) in &mut streams {
        properties.retain(|name, value| match name.as_str() {
            "id" | "mapping_id" => <&str>::try_from(&*value).is_ok(),
            "position" | "size" => value.value_signature() == "(ii)",
            "source_type" => u32::try_from(&*value).is_ok(),
            "pipewire-serial" => u64::try_from(&*value).is_ok(),
            _ => false,
        });
    }
    OwnedValue::try_from(Value::from(streams)).map_err(|_| Error::Response)
}

/// The host may stop a stream at any time, including between calls.
async fn ended(events: &mut MessageStream, peer: &Peer, path: &OwnedObjectPath) {
    while let Some(Ok(message)) = events.next().await {
        if let Some((name, old, _)) = request::ownership_change(&message) {
            if name == DESTINATION && old == peer.owner.as_str() {
                return;
            }
        }
        let header = message.header();
        if message.message_type() == Type::Signal
            && header.sender().map(|value| value.as_str()) == Some(peer.owner.as_str())
            && header.destination().map(|value| value.as_str())
                == peer.bus.unique_name().map(|value| value.as_str())
            && header.path().map(|value| value.as_str()) == Some(path.as_str())
            && header.interface().map(|value| value.as_str()) == Some(SESSION)
            && header.member().map(|value| value.as_str()) == Some("Closed")
        {
            return;
        }
    }
}
