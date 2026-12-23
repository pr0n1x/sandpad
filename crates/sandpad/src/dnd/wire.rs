//! Wayland frames and SCM_RIGHTS are two ordered streams. A read may
//! contain parts of several frames and the descriptors for later frames.

use super::{protocol::Protocol, Direction, Error};
use rustix::net::{
    recvmsg, sendmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags,
    SendAncillaryBuffer, SendAncillaryMessage, SendFlags,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use tokio::io::Interest;
use tokio::net::UnixStream;

/// The object ID and packed length/opcode each occupy one word.
const HEADER: usize = 8;
/// The high half of the second word is the frame length in bytes.
const SIZE_SHIFT: u32 = 16;
/// Keep at most a maximum-size frame ahead of its missing descriptor.
const BUFFER: usize = 1 << SIZE_SHIFT;
/// Linux limits each SCM_RIGHTS message to 253 descriptors.
const MAX_FDS: usize = 253;

pub(super) struct Frame {
    pub id: u32,
    pub opcode: u16,
    pub bytes: Vec<u8>,
    pub fds: Vec<OwnedFd>,
}

impl Frame {
    pub fn word(&self, index: usize) -> Result<u32, Error> {
        word(&self.bytes[HEADER..], index)
    }

    pub fn string(&self, index: usize) -> Result<(&str, usize), Error> {
        let size = self.word(index)? as usize;
        let start = HEADER + (index + 1) * size_of::<u32>();
        let text = self
            .bytes
            .get(start..start + size)
            .and_then(|bytes| bytes.strip_suffix(&[0]))
            .filter(|bytes| !bytes.contains(&0))
            .ok_or(Error::Protocol)?;
        Ok((
            std::str::from_utf8(text).map_err(|_| Error::Protocol)?,
            index + 1 + size.div_ceil(size_of::<u32>()),
        ))
    }

    pub fn replace_opcode(&mut self, opcode: u16) {
        let header = ((self.bytes.len() as u32) << SIZE_SHIFT) | u32::from(opcode);
        self.bytes[4..HEADER].copy_from_slice(&header.to_ne_bytes());
        self.opcode = opcode;
    }

    async fn send(&self, socket: &UnixStream) -> io::Result<()> {
        let mut bytes = &self.bytes[..];
        let fds: Vec<_> = self.fds.iter().map(AsFd::as_fd).collect();
        let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
        let mut control = SendAncillaryBuffer::new(&mut storage);
        if !fds.is_empty() && !control.push(SendAncillaryMessage::ScmRights(&fds)) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        while !bytes.is_empty() {
            let sent = socket
                .async_io(Interest::WRITABLE, || {
                    sendmsg(
                        socket,
                        &[IoSlice::new(bytes)],
                        &mut control,
                        SendFlags::NOSIGNAL,
                    )
                    .map_err(io::Error::from)
                })
                .await?;
            if sent == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            // Even a short write delivers the entire ancillary message.
            control.clear();
            bytes = &bytes[sent..];
        }
        Ok(())
    }
}

fn word(bytes: &[u8], index: usize) -> Result<u32, Error> {
    let start = index * size_of::<u32>();
    let bytes = bytes
        .get(start..start + size_of::<u32>())
        .ok_or(Error::Protocol)?;
    Ok(u32::from_ne_bytes(bytes.try_into().expect("one word")))
}

#[derive(Default)]
struct Input {
    bytes: Vec<u8>,
    start: usize,
    end: usize,
    fds: VecDeque<OwnedFd>,
}

impl Input {
    async fn read(&mut self, socket: &UnixStream) -> Result<bool, Error> {
        if self.start > 0 {
            self.bytes.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        if self.end >= BUFFER {
            return Err(Error::Protocol);
        }
        self.bytes.resize(BUFFER, 0);
        let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
        let mut control = RecvAncillaryBuffer::new(&mut storage);
        let received = socket
            .async_io(Interest::READABLE, || {
                recvmsg(
                    socket,
                    &mut [IoSliceMut::new(&mut self.bytes[self.end..])],
                    &mut control,
                    RecvFlags::CMSG_CLOEXEC,
                )
                .map_err(io::Error::from)
            })
            .await?;
        self.end += received.bytes;
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = message {
                self.fds.extend(fds);
            }
        }
        if received.flags.contains(ReturnFlags::CTRUNC) || self.fds.len() > MAX_FDS {
            return Err(Error::Protocol);
        }
        Ok(received.bytes != 0)
    }

    async fn next(
        &mut self,
        socket: &UnixStream,
        protocol: &RefCell<Protocol>,
        direction: Direction,
    ) -> Result<Option<Frame>, Error> {
        while self.end - self.start < HEADER {
            if !self.read(socket).await? {
                return Ok(None);
            }
        }
        let bytes = &self.bytes[self.start..self.end];
        let id = word(bytes, 0)?;
        let header = word(bytes, 1)?;
        let size = (header >> SIZE_SHIFT) as usize;
        let opcode = header as u16;
        if size < HEADER || !size.is_multiple_of(size_of::<u32>()) {
            return Err(Error::Protocol);
        }
        let count = protocol.borrow().descriptors(direction, id, opcode);
        while self.end - self.start < size || self.fds.len() < count {
            if !self.read(socket).await? {
                return Err(Error::Protocol);
            }
        }
        self.start += size;
        Ok(Some(Frame {
            id,
            opcode,
            bytes: self.bytes[self.start - size..self.start].to_vec(),
            fds: self.fds.drain(..count).collect(),
        }))
    }
}

pub(super) async fn pump(
    from: &UnixStream,
    to: &UnixStream,
    protocol: &RefCell<Protocol>,
    direction: Direction,
) -> Result<(), Error> {
    let mut input = Input::default();
    while let Some(mut frame) = input.next(from, protocol, direction).await? {
        let forward = protocol.borrow_mut().dispatch(direction, &mut frame)?;
        if forward {
            frame.send(to).await?;
        }
    }
    Ok(())
}
