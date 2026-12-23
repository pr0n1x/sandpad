//! Each identity has a separate connection to a particular portal owner.
//! Calls use its unique name so a replacement cannot inherit registration.

use super::{Application, Error, DESTINATION, OBJECT, SETUP_TIMEOUT};
use futures_lite::StreamExt;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};
use zbus::fdo::DBusProxy;
use zbus::names::OwnedUniqueName;
use zbus::{Connection, MessageStream};

#[derive(Clone)]
pub(super) struct Peer {
    pub bus: Connection,
    pub owner: OwnedUniqueName,
    /// Reconnecting after portal loss also starts a new transient scope.
    pub tokens: Arc<Mutex<HashSet<String>>>,
}

#[derive(Default)]
pub(super) struct Host {
    peers: HashMap<Application, CachedPeer>,
}

struct CachedPeer {
    peer: Peer,
    lifetime: oneshot::Sender<()>,
}

impl Host {
    pub(super) async fn peer(&mut self, app: &Application) -> Result<Peer, Error> {
        if let Some(CachedPeer { peer, lifetime }) = self.peers.get(app) {
            if !peer.bus.is_closed()
                && matches!(peer.current_owner().await, Ok(owner) if owner == peer.owner)
                && !lifetime.is_closed()
            {
                return Ok(peer.clone());
            }
            self.peers.remove(app);
        }
        let bus = zbus::connection::Builder::session()?
            .method_timeout(SETUP_TIMEOUT)
            .build()
            .await?;
        super::request::watch_names(&bus, Some(DESTINATION)).await?;
        let mut events = MessageStream::from(&bus);
        let proxy = DBusProxy::new(&bus).await?;
        let owner = match proxy.get_name_owner(DESTINATION.try_into()?).await {
            Err(zbus::fdo::Error::NameHasNoOwner(_)) => {
                proxy
                    .start_service_by_name(DESTINATION.try_into()?, 0)
                    .await?;
                proxy.get_name_owner(DESTINATION.try_into()?).await?
            }
            result => result?,
        };
        if let Application::Desktop(id) = app {
            let options = HashMap::<&str, zbus::zvariant::Value<'_>>::new();
            let response = bus
                .call_method(
                    Some(&owner),
                    OBJECT,
                    Some("org.freedesktop.host.portal.Registry"),
                    "Register",
                    &(id.as_str(), options),
                )
                .await
                .map_err(|source| Error::Registration {
                    id: id.clone(),
                    source: Box::new(source),
                })?;
            peer_reply(&response, &owner)?;
            response.body().deserialize::<()>()?;
        }
        let peer = Peer {
            bus,
            owner,
            tokens: Arc::default(),
        };
        // The same connection may release and reclaim the portal name
        // between two requests. That also ends the registration and tokens.
        let (lifetime, mut dropped) = oneshot::channel();
        let registered = peer.owner.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut dropped => break,
                    event = events.next() => {
                        let Some(Ok(message)) = event else { break };
                        if let Some((name, old, _)) = super::request::ownership_change(&message) {
                            if name == DESTINATION && old == registered.as_str() {
                                break;
                            }
                        }
                    }
                }
            }
        });
        self.peers.insert(
            app.clone(),
            CachedPeer {
                peer: peer.clone(),
                lifetime,
            },
        );
        Ok(peer)
    }
}

pub(super) fn peer_reply(message: &zbus::Message, owner: &OwnedUniqueName) -> Result<(), Error> {
    if !message.data().fds().is_empty()
        || message.header().sender().map(|name| name.as_str()) != Some(owner.as_str())
    {
        return Err(Error::Response);
    }
    Ok(())
}

impl Peer {
    async fn current_owner(&self) -> Result<OwnedUniqueName, Error> {
        Ok(DBusProxy::new(&self.bus)
            .await?
            .get_name_owner(DESTINATION.try_into()?)
            .await?)
    }
}
