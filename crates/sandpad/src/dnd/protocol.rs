//! Track each client's Wayland object space. Server-created offers can
//! be reused as soon as the client destroys them. Client IDs live through
//! the display's delete_id acknowledgement.

use super::extensions;
use super::mapping::View;
use super::transfer::{Drag, Transfers};
use super::wire::Frame;
use super::Direction::{self, ToBox, ToHost};
use super::Error;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// wl_display has the one predefined ID on every connection.
const DISPLAY: u32 = 1;
/// Bound memory used by clients that create objects but never release them.
const MAX_OBJECTS: usize = 65_536;
/// Bound storage for interface names supplied by registry.bind.
const MAX_INTERFACE: usize = 255;
/// The data device protocol introduced actions and finish in version 3.
const WITH_ACTIONS: u32 = 3;
/// wl_data_source.cancelled has the same empty signature as dnd_finished.
const CANCELLED: u16 = 2;

struct Object {
    interface: String,
    version: u32,
}

pub(super) struct Protocol {
    objects: HashMap<u32, Object>,
    drags: HashMap<u32, Rc<Drag>>,
    entered: HashMap<u32, u32>,
    transfers: Transfers,
}

fn uri_list(mime: &str) -> bool {
    let name = mime.split(';').next().unwrap_or_default().trim();
    name.eq_ignore_ascii_case("text/uri-list")
        || name.eq_ignore_ascii_case("application/x-kde4-urilist")
}

impl Protocol {
    pub fn new(view: Arc<View>, slots: Arc<Semaphore>) -> Self {
        Self {
            objects: HashMap::from([(
                DISPLAY,
                Object {
                    interface: "wl_display".into(),
                    version: 1,
                },
            )]),
            drags: HashMap::new(),
            entered: HashMap::new(),
            transfers: Transfers::new(view, slots),
        }
    }

    pub fn descriptors(&self, direction: Direction, id: u32, opcode: u16) -> usize {
        self.objects.get(&id).map_or(0, |object| {
            extensions::descriptors(direction, &object.interface, opcode)
        })
    }

    fn remove(&mut self, id: u32) {
        self.objects.remove(&id);
        self.entered.remove(&id);
        self.entered.retain(|_, offer| *offer != id);
        if let Some(drag) = self.drags.remove(&id) {
            drag.reject();
        }
    }

    fn register(&mut self, id: u32, interface: &str, version: u32) -> Result<(), Error> {
        if id == 0
            || interface.len() > MAX_INTERFACE
            || self.objects.len() >= MAX_OBJECTS
            || self.objects.contains_key(&id)
        {
            return Err(Error::Protocol);
        }
        if matches!(interface, "wl_data_source" | "wl_data_offer") {
            self.drags.insert(id, Rc::default());
        }
        self.objects.insert(
            id,
            Object {
                interface: interface.into(),
                version,
            },
        );
        Ok(())
    }

    /// False suppresses a finish request when a transfer was rejected.
    pub fn dispatch(&mut self, direction: Direction, frame: &mut Frame) -> Result<bool, Error> {
        let id = frame.id;
        let Some(object) = self.objects.get(&id) else {
            return Ok(true);
        };
        let name = object.interface.as_str();
        let version = object.version;
        if let Some((child, index)) = extensions::child(direction, name, frame.opcode) {
            self.register(frame.word(index)?, child, version)?;
            return Ok(true);
        }
        match (direction, name, frame.opcode) {
            (ToBox, "wl_display", 1) => self.remove(frame.word(0)?),
            (ToHost, "wl_registry", 0) => {
                let (interface, version) = frame.string(1)?;
                self.register(frame.word(version + 1)?, interface, frame.word(version)?)?;
            }
            (ToHost, "wl_data_device", 0) => {
                if let Some(source) = self.drags.get(&frame.word(0)?) {
                    source.active.set(true);
                }
            }
            (ToBox, "wl_data_device", 1) => {
                let offer = frame.word(4)?;
                if let Some(drag) = self.drags.get(&offer) {
                    drag.active.set(true);
                    self.entered.insert(id, offer);
                }
            }
            (ToBox, "wl_data_device", 2) => {
                if let Some(drag) = self
                    .entered
                    .remove(&id)
                    .and_then(|offer| self.drags.get(&offer))
                {
                    if !drag.dropped.get() {
                        drag.reject();
                    }
                }
            }
            (ToBox, "wl_data_device", 4) => {
                if let Some(drag) = self
                    .entered
                    .get(&id)
                    .and_then(|offer| self.drags.get(offer))
                {
                    drag.dropped.set(true);
                }
            }
            (ToHost, "wl_data_offer", 2)
            | (
                ToHost,
                "zwp_primary_selection_offer_v1"
                | "gtk_primary_selection_offer"
                | "zwlr_data_control_offer_v1"
                | "ext_data_control_offer_v1",
                1,
            ) => self.remove(id),
            (_, "wl_data_source" | "wl_data_offer", _) => {
                let drag = self.drags.get(&id).ok_or(Error::Protocol)?;
                match (direction, name, frame.opcode) {
                    (ToHost, "wl_data_source", 0) | (ToBox, "wl_data_offer", 0) => {
                        if uri_list(frame.string(0)?.0) {
                            drag.advertised.set(true);
                        }
                    }
                    (ToHost, "wl_data_source", 1) | (ToBox, "wl_data_source", CANCELLED) => {
                        drag.reject()
                    }
                    (ToHost, "wl_data_source", 2) | (ToBox, "wl_data_offer", 1)
                        if version >= WITH_ACTIONS =>
                    {
                        drag.actions(frame.word(0)?)
                    }
                    (ToBox, "wl_data_source", 5) | (ToBox, "wl_data_offer", 2)
                        if version >= WITH_ACTIONS =>
                    {
                        drag.action(frame.word(0)?)
                    }
                    (ToHost, "wl_data_offer", 4) if version >= WITH_ACTIONS => {
                        drag.preferred(frame.word(1)?)
                    }
                    (ToBox, "wl_data_source", 3) => drag.dropped.set(true),
                    (ToHost, "wl_data_offer", 3) => return Ok(drag.finish()),
                    (ToBox, "wl_data_source", 4) if !drag.finish() => {
                        frame.replace_opcode(CANCELLED)
                    }
                    (ToHost, "wl_data_offer", 1) | (ToBox, "wl_data_source", 1)
                        if drag.active.get() =>
                    {
                        if !uri_list(frame.string(0)?.0) {
                            drag.other_format.set(true);
                            return Ok(true);
                        }
                        drag.advertised.set(true);
                        // The data flows in the opposite direction to the
                        // request/event carrying the pipe's write end.
                        let flow = match direction {
                            ToHost => ToBox,
                            ToBox => ToHost,
                        };
                        let fd = frame.fds.first_mut().ok_or(Error::Protocol)?;
                        self.transfers.start(drag.clone(), flow, fd)?;
                    }
                    _ => (),
                }
            }
            _ => (),
        }
        Ok(true)
    }
}
