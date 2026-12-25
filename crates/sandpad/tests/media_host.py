"""Exercise the launcher against a private, restartable stand-in for the desktop."""
from contextlib import ExitStack
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

import dbus
import dbus.mainloop.glib
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
launcher, directory, client, scenario, limit = sys.argv[1:]
timeout = int(limit)
# Shutdown must interrupt a five-second player call.
shutdown_timeout = 2
root = Path(directory)
address = 'unix:path=' + str(root / 'host')
env = dict(os.environ, HOME=str(root / 'home'), XDG_RUNTIME_DIR=str(root / 'run'),
           WAYLAND_DISPLAY='wayland-0', DBUS_SESSION_BUS_ADDRESS=address)
path = '/org/mpris/MediaPlayer2'
player = 'org.mpris.MediaPlayer2.Player'
props = 'org.freedesktop.DBus.Properties'
grant = ['-a', 'mediactl']
changes = []


def read(process):
    assert select.select([process.stdout], [], [], timeout)[0], 'no response'
    line = process.stdout.readline()
    assert line, process.poll()
    return line.decode().strip()


def stop(process, sig=signal.SIGTERM):
    if process.poll() is None:
        process.send_signal(sig)
    process.wait(timeout=shutdown_timeout)


def host():
    daemon = subprocess.Popen(['dbus-daemon', '--nofork', '--print-address=1',
                               '--config-file=' + str(root / 'host.conf')],
                              stdout=subprocess.PIPE)
    cleanup.callback(stop, daemon)
    assert read(daemon).startswith(address)
    bus = dbus.bus.BusConnection(address)
    bus.set_exit_on_disconnect(False)
    bus.request_name('org.example.HostOnly')
    bus.add_signal_receiver(lambda *args: changes.append(args), signal_name='PropertiesChanged',
                            dbus_interface=props, path=path)
    return daemon, bus


def start(*options, box=root / 'box'):
    location = ['-b', str(box)] if box is not None else []
    child = subprocess.Popen([launcher, *location, *options,
                              '/usr/bin/python3', '-u', '-c', client], env=env,
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)
    cleanup.callback(stop, child)
    assert read(child).startswith(':')
    return child


def send(child, action):
    child.stdin.write((action + '\n').encode())
    assert read(child) == action


def wait(condition):
    deadline = time.monotonic() + timeout
    context = GLib.MainContext.default()
    while time.monotonic() < deadline:
        context.iteration(False)
        result = condition()
        if result:
            return result
        time.sleep(0.01)
    raise AssertionError(('condition timed out', condition, names(), changes))


def names():
    return {str(n) for n in bus.list_names() if n.startswith('org.mpris.MediaPlayer2.sandpad.')}


def call(name, interface, method, signature='', args=()):
    return bus.call_blocking(name, path, interface, method, signature, args, timeout=timeout)


def status(name):
    return call(name, props, 'Get', 'ss', (player, 'PlaybackStatus'))


def denied(*args):
    try:
        call(*args)
    except dbus.DBusException as error:
        assert error.get_dbus_name() != 'org.freedesktop.DBus.Error.NoReply'
        return
    raise AssertionError(args)


def check_identity(name, expected, *, desktop=None):
    interface = 'org.mpris.MediaPlayer2'
    fields = call(name, props, 'GetAll', 's', (interface,))
    assert fields['Identity'] == expected, fields
    assert call(name, props, 'Get', 'ss', (interface, 'Identity')) == fields['Identity']
    xml = ET.fromstring(call(name, 'org.freedesktop.DBus.Introspectable', 'Introspect'))
    entry = xml.find(f"interface[@name='{interface}']/property[@name='DesktopEntry']")
    if desktop:
        assert entry is not None
        assert fields['DesktopEntry'] == desktop, fields
        assert call(name, props, 'Get', 'ss', (interface, 'DesktopEntry')) == desktop
    else:
        assert entry is None and 'DesktopEntry' not in fields
        denied(name, props, 'Get', 'ss', (interface, 'DesktopEntry'))
    assert not call(name, props, 'Get', 'ss', (player, 'Metadata'))


(root / 'host.conf').write_text(f"""<busconfig>
  <type>session</type><auth>EXTERNAL</auth><apparmor mode="disabled"/>
  <listen>{address}</listen>
  <policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>
  <allow own="*"/></policy>
</busconfig>""")
if scenario == 'desktop':
    with ExitStack() as cleanup:
        daemon, bus = host()
        first = start(*grant)
        send(first, 'register')
        one, = wait(names)
        joined = start(*grant, '--desktop', 'file:///apps/firefox%2Drunet.desktop')
        send(joined, 'handoff')
        check_identity(one, 'Sandpad (box)')
        send(first, 'release')
        wait(lambda: not names())
        send(joined, 'register')
        two, = wait(names)
        check_identity(two, 'firefox-runet', desktop='firefox-runet')

        separate = start(*grant, '-Z', '-z', 'media', '--desktop', 'firefox-runet.desktop')
        send(separate, 'register')
        three, = wait(lambda: names() - {two})
        check_identity(three, 'firefox-runet', desktop='firefox-runet')
        call(two, player, 'Pause')
        assert read(joined) == 'pause'
        wait(lambda: status(two) == 'Paused')
        assert status(three) == 'Playing'

        bus.close()
        stop(daemon)
        daemon, bus = host()
        wait(lambda: len(names()) == 2)
        for name in names():
            check_identity(name, 'firefox-runet', desktop='firefox-runet')
        playing, = [name for name in names() if status(name) == 'Playing']
        call(playing, player, 'Pause')
        assert read(separate) == 'pause'
        stop(separate)
        wait(lambda: len(names()) == 1)
        send(joined, 'release')
        wait(lambda: not names())
        send(first, 'register')
        new, = wait(names)
        check_identity(new, 'Sandpad (box)')
        stop(joined)
        stop(first)
        wait(lambda: not names())
        wait(lambda: not list((root / 'run').glob('sandpad-bus-*')))
    sys.exit(0)

with ExitStack() as cleanup:
    daemon, bus = host()
    private = start()
    send(private, 'register')
    first = start(*grant)
    send(first, 'register')
    one, = wait(names)
    assert status(one) == 'Playing'
    state = call(one, props, 'GetAll', 's', (player,))
    assert not state['Metadata'] and not state['CanSeek'] and state['CanPause']
    check_identity(one, 'Sandpad (box)')
    denied(one, player, 'OpenUri', 's', ('file:///secret',))
    denied(one, player, 'PlayPause', 's', ('extra',))
    denied(one, 'org.mpris.MediaPlayer2', 'Quit')
    denied(one, props, 'Set', 'ssv', (player, 'Volume', 0.1))
    for method, event, expected in [('PlayPause', 'toggle', 'Paused'),
                                    ('Play', 'play', 'Playing'),
                                    ('Pause', 'pause', 'Paused'),
                                    ('PlayPause', 'toggle', 'Playing')]:
        changes.clear()
        call(one, player, method)
        assert read(first) == event
        wait(lambda: changes)
        assert changes == [(player, {'PlaybackStatus': expected}, [])], changes
        assert status(one) == expected

    # A named daemon adds a second player with exactly the same private name.
    named = ['-Z', '-z', 'media']
    second = start(*grant, *named)
    send(second, 'register')
    two, = wait(lambda: names() - {one})
    check_identity(two, 'Sandpad (media)')
    send(second, 'invalidate')
    wait(lambda: status(two) == 'Paused')
    assert status(one) == 'Playing'
    mismatch = subprocess.run([launcher, '-b', str(root / 'box'), *named, 'true'],
                              capture_output=True, timeout=timeout, env=env)
    assert mismatch.returncode and b'-a mediactl' in mismatch.stderr

    replacement = start(*grant)
    send(first, 'release')
    wait(lambda: names() == {two})
    send(replacement, 'register')
    new, = wait(lambda: names() - {two})
    assert new != one
    denied(one, player, 'PlayPause')
    call(new, player, 'Pause')
    assert read(replacement) == 'pause'
    wait(lambda: status(new) == 'Paused')

    bus.close()
    stop(daemon)
    send(second, 'release')
    daemon, bus = host()
    current, = wait(names)
    check_identity(current, 'Sandpad (box)')
    assert status(current) == 'Paused'
    call(current, player, 'Play')
    assert read(replacement) == 'play'
    send(replacement, 'stall')
    assert read(replacement) == 'waiting'
    stop(first, signal.SIGINT)
    wait(lambda: not names())
    stop(private)
    stop(second)
    wait(lambda: not list((root / 'run').glob('sandpad-bus-*')))

    for box, expected in [(None, 'Sandpad'), ('runet', 'Sandpad (runet)')]:
        child = start(*grant, box=box)
        send(child, 'register')
        name, = wait(names)
        check_identity(name, expected)
        stop(child)
        wait(lambda: not names())

    crowded = start(*grant)
    send(crowded, 'register')
    original, = wait(names)
    send(crowded, 'fill')
    wait(lambda: len(names()) == 16)
    send(crowded, 'release')
    wait(lambda: original not in names() and len(names()) == 16)
    stop(crowded, signal.SIGTERM)
    wait(lambda: not names())

    (root / 'dbus-daemon').symlink_to('/bin/false')
    broken = dict(env, PATH=directory + ':' + env['PATH'])
    failed = subprocess.run([launcher, *grant, 'echo', 'started'], env=broken,
                            timeout=timeout, capture_output=True)
    assert failed.returncode and not failed.stdout, failed
    assert b'private session bus did not start' in failed.stderr, failed.stderr
