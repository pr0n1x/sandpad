//! One desktop player per MPRIS registration on the private bus.

mod player;

use super::{bounded, host::peer_reply, request, Application, Error, Launches, SETUP_TIMEOUT};
use crate::cli::Cli;
use crate::util::warn;
use futures_lite::StreamExt;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch, Notify, RwLock};
use tokio::task::JoinHandle;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::message::Type;
use zbus::names::OwnedUniqueName;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MessageStream};

/// MPRIS players may choose the suffix, including an instance identifier.
const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// All MPRIS instances serve this same path on their own connection.
const PATH: &str = "/org/mpris/MediaPlayer2";
/// Only the playback interface contributes private state.
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// MPRIS uses standard D-Bus property reads and notifications.
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Limit the host connections and concurrent calls one sandbox can consume.
const MAX_PLAYERS: usize = 16;
/// Allow a player to finish exporting its object after acquiring its name.
const FIRST_RETRY: Duration = Duration::from_millis(250);
/// Keep an offline desktop or broken player from generating busy work.
const MAX_RETRY: Duration = Duration::from_secs(10);

/// Keep the sandbox visible in the widget even for unnamed launches.
const SANDBOX: &str = "Sandpad";

pub(super) fn sandbox_label(options: &Cli) -> Arc<str> {
    let name = [options.zygote.as_deref(), options.box_.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|value| Path::new(value).file_name()?.to_str())
        .find(|name| !name.trim().is_empty() && !name.contains(char::is_control));
    match name {
        Some(name) => format!("{SANDBOX} ({name})").into(),
        None => SANDBOX.into(),
    }
}

pub(super) struct Players {
    label: Arc<str>,
    launches: Arc<RwLock<Launches>>,
    bus: Connection,
    events: MessageStream,
    active: HashMap<String, Registration>,
    waiting: BTreeMap<String, OwnedUniqueName>,
}

struct Registration {
    owner: OwnedUniqueName,
    refresh: Arc<Notify>,
    task: JoinHandle<()>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Players {
    pub(super) async fn new(
        bus: Connection,
        launches: Arc<RwLock<Launches>>,
        label: Arc<str>,
    ) -> Result<Self, Error> {
        let events = MessageStream::from(&bus);
        let proxy = DBusProxy::new(&bus).await?;
        request::watch_names(&bus, None).await?;
        proxy
            .add_match_rule(
                zbus::MatchRule::builder()
                    .msg_type(Type::Signal)
                    .path(PATH)?
                    .interface(PROPERTIES)?
                    .member("PropertiesChanged")?
                    .arg(0, PLAYER)?
                    .build(),
            )
            .await?;
        let mut players = Self {
            label,
            launches,
            bus: bus.clone(),
            events,
            active: HashMap::new(),
            waiting: BTreeMap::new(),
        };
        for name in proxy.list_names().await? {
            if name.starts_with(PREFIX) {
                match proxy.get_name_owner(name.as_ref()).await {
                    Ok(owner) => players.register(name.to_string(), owner),
                    Err(zbus::fdo::Error::NameHasNoOwner(_)) => continue,
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(players)
    }

    fn register(&mut self, name: String, owner: OwnedUniqueName) {
        if self.active.len() >= MAX_PLAYERS {
            self.waiting.insert(name, owner);
            return;
        }
        let refresh = Arc::new(Notify::new());
        let source = Source {
            label: Arc::clone(&self.label),
            bus: self.bus.clone(),
            owner: owner.clone(),
            refresh: refresh.clone(),
        };
        let task = tokio::spawn(source.run(Arc::clone(&self.launches)));
        self.active.insert(
            name,
            Registration {
                owner,
                refresh,
                task,
            },
        );
    }

    pub(super) async fn serve(mut self) -> Result<(), Error> {
        while let Some(message) = self.events.next().await {
            let message = message?;
            if let Some((name, _, new)) = request::ownership_change(&message) {
                if !name.starts_with(PREFIX) {
                    continue;
                }
                self.active.remove(&name);
                self.waiting.remove(&name);
                if !new.is_empty() {
                    self.register(name, new.try_into()?);
                } else if self.active.len() < MAX_PLAYERS {
                    if let Some((name, owner)) = self.waiting.pop_first() {
                        self.register(name, owner);
                    }
                }
            } else if message.message_type() == Type::Signal {
                let header = message.header();
                if header.path().map(|path| path.as_str()) == Some(PATH)
                    && header.interface().map(|name| name.as_str()) == Some(PROPERTIES)
                    && header.member().map(|name| name.as_str()) == Some("PropertiesChanged")
                {
                    for player in self.active.values() {
                        if header.sender() == Some(&player.owner) {
                            // Coalesce bursts and refresh invalidated fields from the owner.
                            player.refresh.notify_one();
                        }
                    }
                }
            }
        }
        Err(Error::Disconnected)
    }
}

struct Source {
    label: Arc<str>,
    bus: Connection,
    owner: OwnedUniqueName,
    refresh: Arc<Notify>,
}

#[derive(Clone, Copy, PartialEq)]
struct State {
    status: &'static str,
    control: bool,
    play: bool,
    pause: bool,
}

impl Source {
    async fn state(&self) -> Result<State, Error> {
        let reply = self
            .bus
            .call_method(Some(&self.owner), PATH, Some(PROPERTIES), "GetAll", &PLAYER)
            .await?;
        peer_reply(&reply, &self.owner)?;
        let properties: HashMap<String, OwnedValue> = reply.body().deserialize()?;
        let get = |key: &str| properties.get(key).ok_or(Error::PlayerState);
        let flag = |key| bool::try_from(get(key)?).map_err(|_| Error::PlayerState);
        let status = match <&str>::try_from(get("PlaybackStatus")?) {
            Ok("Playing") => "Playing",
            Ok("Paused") => "Paused",
            Ok("Stopped") => "Stopped",
            _ => return Err(Error::PlayerState),
        };
        let control = flag("CanControl")?;
        Ok(State {
            status,
            control,
            play: control && flag("CanPlay")?,
            pause: control && flag("CanPause")?,
        })
    }

    async fn command(&self, method: &'static str) -> Result<(), Error> {
        let reply = self
            .bus
            .call_method(Some(&self.owner), PATH, Some(PLAYER), method, &())
            .await?;
        peer_reply(&reply, &self.owner)?;
        reply.body().deserialize::<()>()?;
        Ok(())
    }

    async fn run(self, launches: Arc<RwLock<Launches>>) {
        let desktop = match bounded(request::application(&self.bus, &self.owner, &launches)).await {
            Ok(Some(Application::Desktop(id))) => Some(id),
            Ok(_) => None,
            Err(error) => {
                warn(format!("mediactl: cannot identify player: {error}"));
                None
            }
        };
        let mut retry = FIRST_RETRY;
        loop {
            let result = match bounded(self.publish(desktop.as_deref())).await {
                Ok(publication) => {
                    retry = FIRST_RETRY;
                    self.serve(publication).await
                }
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                if retry == FIRST_RETRY {
                    warn(format!("mediactl: {error}, retrying"));
                }
            }
            tokio::time::sleep(retry).await;
            retry = (retry * 2).min(MAX_RETRY);
        }
    }

    async fn publish(&self, desktop: Option<&str>) -> Result<Publication, Error> {
        let (state, current) = watch::channel(self.state().await?);
        let (send, commands) = mpsc::channel(1);
        let builder = zbus::connection::Builder::session()?
            .method_timeout(SETUP_TIMEOUT)
            .serve_at(PATH, player::Player { current, send })?;
        let host = match desktop {
            Some(id) => builder.serve_at(PATH, player::Desktop(id.to_owned()))?,
            None => builder.serve_at(PATH, player::Sandbox(Arc::clone(&self.label)))?,
        }
        .build()
        .await?;
        let id = host
            .unique_name()
            .ok_or(Error::Peer)?
            .as_str()
            .replace([':', '.'], "_");
        let name = format!("{PREFIX}sandpad.instance{id}");
        if host
            .request_name_with_flags(name, RequestNameFlags::DoNotQueue.into())
            .await?
            != RequestNameReply::PrimaryOwner
        {
            return Err(Error::Peer);
        }
        Ok(Publication {
            host,
            state,
            commands,
        })
    }

    async fn serve(&self, mut publication: Publication) -> Result<(), Error> {
        loop {
            tokio::select! {
                _ = publication.host.closed() => return Err(Error::Disconnected),
                _ = self.refresh.notified() => {
                    let state = bounded(self.state()).await?;
                    bounded(publication.update(state)).await?;
                }
                command = publication.commands.recv() => {
                    let command = command.ok_or(Error::Disconnected)?;
                    let result = bounded(self.command(command.method)).await;
                    if command.reply.send(result.is_ok()).is_err() {
                        return Err(Error::Disconnected);
                    }
                }
            }
        }
    }
}

struct Publication {
    host: Connection,
    state: watch::Sender<State>,
    commands: mpsc::Receiver<player::Command>,
}

impl Publication {
    async fn update(&self, state: State) -> Result<(), Error> {
        let old = self.state.send_replace(state);
        let mut changes = HashMap::new();
        if old.status != state.status {
            changes.insert("PlaybackStatus", Value::from(state.status));
        }
        for (key, before, after) in [
            ("CanControl", old.control, state.control),
            ("CanPlay", old.play, state.play),
            ("CanPause", old.pause, state.pause),
        ] {
            if before != after {
                changes.insert(key, Value::from(after));
            }
        }
        if !changes.is_empty() {
            self.host
                .emit_signal(
                    None::<&str>,
                    PATH,
                    PROPERTIES,
                    "PropertiesChanged",
                    &(PLAYER, changes, Vec::<&str>::new()),
                )
                .await?;
        }
        Ok(())
    }
}
