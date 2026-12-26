"""A private compositor and a scripted native Wayland client on real sockets."""
import array
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys

launcher, directory, seconds, program = sys.argv[1:]
timeout = int(seconds)
root = Path(directory)
home = root / "home"
run = root / "run"
display = run / "wayland-test"
backing = root / "box" / home.relative_to("/")
share = home / "shared"
alias = home / "alias"
nested = share / "nested"
private = "same #50% café.txt"
uri = "text/uri-list"
copy, move, ask = 1, 2, 4
device, source, offer = 4, 5, 0xff000000


def word(value):
    return struct.pack("=I", value)


def argument(value):
    if isinstance(value, int):
        return word(value)
    data = value.encode() + b"\0"
    return word(len(data)) + data + b"\0" * (-len(data) % 4)


def frame(obj, opcode, *args):
    data = b"".join(map(argument, args))
    return word(obj) + word((len(data) + 8) << 16 | opcode) + data


def send(data, *fds):
    rights = [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", fds))] if fds else []
    assert sock.sendmsg([data], rights) == len(data)
    for fd in fds:
        os.close(fd)


def expect(data, count=0):
    received = b""
    fds = array.array("i")
    while len(received) < len(data):
        chunk, control, flags, _ = sock.recvmsg(len(data) - len(received), 256)
        assert chunk and not flags, (data, received)
        received += chunk
        for level, kind, payload in control:
            assert (level, kind) == (socket.SOL_SOCKET, socket.SCM_RIGHTS)
            fds.frombytes(payload)
    assert received == data, (received, data)
    assert len(fds) == count, fds
    return fds


def urls(*paths):
    return b"".join(path.as_uri().encode() + b"\r\n" for path in paths)


def read(fd, expected):
    with os.fdopen(fd, "rb") as pipe:
        actual = pipe.read()
        assert actual == expected, (actual, expected)


def write(fd, data):
    with os.fdopen(fd, "wb") as pipe:
        pipe.write(data)


def exercise(client):
    request = send if client else expect
    event = expect if client else send
    setup = (frame(1, 1, 2) + frame(2, 0, 1, "wl_data_device_manager", 3, 3)
             + frame(3, 1, device, 20) + frame(2, 0, 2, "wl_shm", 1, 6)
             + frame(2, 0, 3, "zwp_linux_dmabuf_v1", 4, 7) + frame(7, 2, 8))
    # Split the first header across writes, then batch several FDs per send.
    if client:
        send(setup[:3])
        send(setup[3:])
    else:
        expect(setup)
    event(frame(2, 0, 4, "custom_extension", 1))
    params = frame(6, 0, 9, 4) + frame(6, 0, 10, 4)
    if client:
        send(params, os.open("/dev/null", os.O_RDONLY), os.open("/dev/zero", os.O_RDONLY))
    else:
        null, zero = expect(params, 2)
        assert os.read(null, 1) == b"" and os.read(zero, 1) == b"\0"
        os.close(null)
        os.close(zero)

    def outbound(data, expected, action, clipboard=False):
        request(frame(3, 0, source) + frame(source, 0, uri))
        if clipboard:
            request(frame(device, 1, source, 1))
        else:
            request(frame(source, 2, action) + frame(device, 0, source, 21, 0, 1))
            event(frame(source, 5, action) + frame(source, 3))
        message = frame(8, 1, 8) + frame(source, 1, uri)
        if client:
            table, writer = expect(message, 2)
            assert os.read(table, 1) == b"\0"
            os.close(table)
            write(writer, data)
        else:
            reader, writer = os.pipe()
            send(message, os.open("/dev/zero", os.O_RDONLY), writer)
            read(reader, expected)
        if not clipboard:
            event(frame(source, 2 if client and not expected else 4))
        request(frame(source, 1))
        event(frame(1, 1, source))

    raw = urls(home / private)
    stored = urls(backing / private)
    shared = urls(share / "file")
    readonly = urls(nested / "file")
    outbound(raw, raw, copy, clipboard=True)
    outbound(raw, stored, copy)
    outbound(urls(alias / "file"), shared, move)
    outbound(shared + readonly, b"", move)
    outbound(readonly, b"", move)

    def enter(obj, action, actions, mime):
        event(frame(device, 0, obj) + frame(obj, 0, mime)
              + frame(obj, 1, actions) + frame(device, 1, 1, 21, 0, 0, obj)
              + frame(obj, 2, action))

    def receive(obj, data, expected, mime):
        message = frame(obj, 1, mime)
        if client:
            reader, writer = os.pipe()
            send(message, writer)
            read(reader, expected)
        else:
            writer, = expect(message, 1)
            write(writer, data)

    def finish(obj, success):
        if client or success:
            request(frame(obj, 3))
        request(frame(obj, 2))

    def inbound(data, expected, action=copy, early=False, late=None, mime=uri):
        enter(offer, action, copy if early else copy | move, mime)
        if not early:
            event(frame(device, 4))
        receive(offer, data, expected, mime)
        if early:
            request(frame(offer, 0, 1, mime))
            if late:
                event(frame(offer, 2, late))
            event(frame(device, 4))
        if action == ask:
            request(frame(offer, 4, move, move))
        finish(offer, bool(expected) and not late)

    inbound(stored, raw, move)
    inbound(raw, b"")
    inbound(stored + raw, b"")
    inbound(readonly, readonly)
    inbound(readonly, b"", move)
    inbound(shared + readonly, b"", move)
    inbound(shared, shared, ask)
    inbound(readonly, b"", ask)
    inbound(readonly, readonly, early=True)
    inbound(readonly, readonly, early=True, late=move)
    inbound(urls(share, share / "link"), urls(share, share / "link"))
    inbound(urls(share / "escape"), b"")
    inbound(urls(share / "locked"), b"", move)
    inbound(urls(share / "locked"), urls(share / "locked"))
    inbound(urls(alias / "file"), shared, mime="application/x-kde4-urilist")
    inbound(urls(share / "no-remove" / "file"), b"", move)
    inbound(urls(share / "no-remove" / "file"), urls(share / "no-remove" / "file"))
    inbound(urls(backing / "shared" / "file"), b"")
    inbound(stored + shared, raw + shared)
    inbound(shared + b"file://foreign/abc\n", b"")
    inbound(shared + b"https://example.org/\n", b"")
    inbound(b"#\n" * 2048 + shared, b"")
    inbound(b"#" * (1024 * 1024) + b"\n", b"")
    inbound(shared + b"file:///tmp/%zz\n", b"")
    inbound(shared + b"file:///tmp/%2e%2e/etc/passwd\n", b"")
    inbound(b"https://example.org/\r\n", b"https://example.org/\r\n")
    inbound(b"plain text", b"plain text", mime="text/plain")
    # A browser can offer a link in both formats. Only text is requested.
    event(frame(device, 0, offer) + frame(offer, 0, uri) + frame(offer, 0, "text/plain")
          + frame(offer, 1, copy) + frame(device, 1, 1, 21, 0, 0, offer)
          + frame(offer, 2, copy) + frame(device, 4))
    receive(offer, raw, raw, "text/plain")
    finish(offer, True)
    # Leave an offer pending, then complete a second while its pipe is open.
    enter(offer, move, move, uri)
    event(frame(device, 4))
    message = frame(offer, 1, uri)
    if client:
        reader, writer = os.pipe()
        send(message, writer)
    else:
        writer, = expect(message, 1)
    enter(offer + 1, copy, copy, uri)
    event(frame(device, 4))
    receive(offer + 1, shared, shared, uri)
    finish(offer + 1, True)
    finish(offer, False)
    if client:
        read(reader, b"")
    else:
        os.close(writer)
    event(frame(1, 1, 6))


if launcher == "client":
    assert "WAYLAND_SOCKET" not in os.environ
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(timeout)
        sock.connect(str(display))
        exercise(True)
    sys.exit(0)

os.environ.update(HOME=str(home), XDG_RUNTIME_DIR=str(run), WAYLAND_DISPLAY=display.name)
os.environ.pop("LD_PRELOAD", None)
os.environ["WAYLAND_SOCKET"] = "999"
for folder in [backing, nested]:
    folder.mkdir(parents=True)
alias.symlink_to(share)
(backing / "shared").mkdir()
(backing / "shared" / "file").touch()
(share / "no-remove").mkdir()
(share / "no-remove" / "file").touch()
(share / "no-remove").chmod(0o555)
for path in [home / private, backing / private, share / "file", nested / "file", share / "locked"]:
    path.write_text(str(path))
(share / "locked").chmod(0o444)
(share / "link").symlink_to("file")
(share / "escape").symlink_to(home / private)
base = [launcher, "-b", root / "box", "-z", "wayland", "-w", alias, "-r", nested]
granted = [*base, "-a", "dndwhost"]


def launch(args, *cmd):
    return subprocess.run([*args, *cmd], capture_output=True, timeout=timeout)


assert launch(granted, "true").returncode != 0
assert not list(run.glob("sandpad-dnd-*"))
with socket.socket(socket.AF_UNIX) as listener:
    listener.settimeout(timeout)
    listener.bind(str(display))
    listener.listen()
    stat = ["stat", "-Lc", "%i", display]
    direct = launch(base, "-a", "wayland", *stat)
    assert direct.returncode == 0, direct.stderr
    assert int(direct.stdout) == display.stat().st_ino
    owner = subprocess.Popen([*granted, "/usr/bin/python3", "-c", program,
                              "client", directory, seconds, ""])
    try:
        sock, _ = listener.accept()
        with sock:
            sock.settimeout(timeout)
            joined = launch(granted, *stat)
            assert joined.returncode == 0, joined.stderr
            assert joined.stdout != direct.stdout
            assert launch(granted, "sh", "-c", 'test -z "$WAYLAND_SOCKET"').returncode == 0
            mismatch = launch(base, "true")
            assert mismatch.returncode and b"dndwhost" in mismatch.stderr, mismatch.stderr
            reordered = [*base[:5], "-r", nested, "-w", alias, "-a", "dndwhost"]
            diff = launch(reordered, "true")
            assert diff.returncode and b"order" in diff.stderr, diff.stderr
            exercise(False)
        assert owner.wait(timeout) == 0
    finally:
        if owner.poll() is None:
            owner.terminate()
            owner.wait(timeout)
    assert not list(run.glob("sandpad-dnd-*"))
    assert (nested / "file").is_file()
    (share / "no-remove").chmod(0o755)
    owner = subprocess.Popen([*granted, "sleep", seconds])
    try:
        sock, _ = listener.accept()
        sock.close()
        assert launch(granted, "true").returncode == 0
    finally:
        owner.terminate()
        owner.wait(timeout)
    assert not list(run.glob("sandpad-dnd-*"))
