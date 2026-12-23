//! Transfer pipes are independent of protocol forwarding. A display round
//! trip must still work while the producer or consumer waits for input.

use super::mapping::{Selection, View, MAX_BYTES};
use super::{Direction, Error};
use crate::util::warn;
use std::cell::Cell;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe;
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// Wayland's dnd_action bitmask, also used for preferred actions.
const COPY: u32 = 1;
/// A successful move allows the source to delete its original.
const MOVE: u32 = 2;
/// The receiver still has to choose the final action after the drop.
const ASK: u32 = 4;
/// Limit outstanding pipes and filesystem lookups across the sandbox.
pub(super) const MAX_TRANSFERS: usize = 32;
/// Bound stalled transfers independently of how long the user drags.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Drag {
    pub active: Cell<bool>,
    pub advertised: Cell<bool>,
    pub other_format: Cell<bool>,
    pub dropped: Cell<bool>,
    action: Cell<u32>,
    actions: Cell<u32>,
    pending: Cell<usize>,
    delivered: Cell<bool>,
    read_only: Cell<bool>,
    rejected: Cell<bool>,
    cancelled: Notify,
}

impl Drag {
    pub fn actions(&self, actions: u32) {
        self.actions.set(actions);
    }

    pub fn action(&self, action: u32) {
        self.action.set(action);
        if self.read_only.get() && action != COPY {
            self.reject();
        }
    }

    pub fn preferred(&self, action: u32) {
        if self.dropped.get() && self.action.get() == ASK {
            self.action(action);
        }
    }

    pub fn reject(&self) {
        self.rejected.set(true);
        self.cancelled.notify_waiters();
    }

    fn permits(&self, selection: &Selection) -> bool {
        if self.rejected.get() {
            return false;
        }
        if !selection.files || selection.writable {
            return true;
        }
        // A pre-drop read can race a late move. Only deliver read-only
        // files if the action is fixed or the source can only copy.
        let only_copy = self.actions.get() & (MOVE | ASK) == 0;
        if only_copy || (self.dropped.get() && self.action.get() == COPY) {
            self.read_only.set(true);
            return matches!(self.action.get(), 0 | COPY);
        }
        false
    }

    pub fn finish(&self) -> bool {
        if !self.active.get() || !self.advertised.get() {
            return true;
        }
        // A browser can offer a link both as text and as a URI list.
        // Only a verified list can authorize deleting a file source.
        let alternate_copy = self.other_format.get() && self.action.get() == COPY;
        let valid = self.dropped.get()
            && (self.delivered.get() || alternate_copy)
            && !self.rejected.get()
            && self.pending.get() == 0
            && matches!(self.action.get(), COPY | MOVE)
            && !(self.read_only.get() && self.action.get() == MOVE);
        if !valid {
            self.reject();
        }
        valid
    }
}

pub(super) struct Transfers {
    view: Arc<View>,
    slots: Arc<Semaphore>,
    workers: JoinSet<()>,
}

impl Transfers {
    pub fn new(view: Arc<View>, slots: Arc<Semaphore>) -> Self {
        Self {
            view,
            slots,
            workers: JoinSet::new(),
        }
    }

    pub fn start(
        &mut self,
        drag: Rc<Drag>,
        direction: Direction,
        fd: &mut OwnedFd,
    ) -> Result<(), Error> {
        while let Some(done) = self.workers.try_join_next() {
            done?;
        }
        let (writer, reader) = pipe::pipe()?;
        let output = std::mem::replace(fd, writer.into_blocking_fd()?);
        let Ok(slot) = self.slots.clone().try_acquire_owned() else {
            drag.reject();
            return Ok(());
        };
        let view = self.view.clone();
        drag.pending.set(drag.pending.get() + 1);
        self.workers.spawn_local(async move {
            if !drag.rejected.get() {
                let transfer = async {
                    let mut output = pipe::Sender::from_owned_fd(output)?;
                    let mut input = Vec::new();
                    reader
                        .take((MAX_BYTES + 1) as u64)
                        .read_to_end(&mut input)
                        .await?;
                    if input.len() > MAX_BYTES {
                        return Err(Error::Unreachable);
                    }
                    let (_slot, selection) = tokio::task::spawn_blocking(move || {
                        (slot, view.translate(direction, input))
                    })
                    .await?;
                    let selection = selection?;
                    if !drag.permits(&selection) {
                        return Err(Error::Unreachable);
                    }
                    output.write_all(&selection.bytes).await?;
                    Ok(())
                };
                tokio::select! {
                    _ = drag.cancelled.notified() => (),
                    result = timeout(TRANSFER_TIMEOUT, transfer) => match result {
                        Ok(Ok(())) => drag.delivered.set(true),
                        Ok(Err(error)) => {
                            warn(format!("file drop: {error}"));
                            drag.reject();
                        }
                        Err(_) => drag.reject(),
                    }
                }
            }
            drag.pending.set(drag.pending.get() - 1);
        });
        Ok(())
    }
}
