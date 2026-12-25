"""A mock portal on a throwaway host bus, never the desktop session."""
import os
import select
import socket
from pathlib import Path
import subprocess
import sys
import threading
import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
launcher, root, client, screenshot_client, cast_client, limit = sys.argv[1:]
timeout = int(limit)
service = 'org.freedesktop.portal.Desktop'
path = '/org/freedesktop/portal/desktop'
request = 'org.freedesktop.portal.Request'
registered, calls, pending = {}, [], {}
closed = threading.Event()


cast = 'org.freedesktop.portal.ScreenCast'
session = 'org.freedesktop.portal.Session'
sessions, selections = {}, []
session_closed = threading.Event()


def respond(connection, sender, options, result, status=0):
    handle = path + '/request/' + sender[1:].replace('.', '_') + '/' + options['handle_token']
    signal = dbus.lowlevel.SignalMessage(handle, request, 'Response')
    signal.set_destination(sender)
    signal.append(status, result, signature='ua{sv}')
    connection.send_message(signal)
    return handle


class SessionClose(dbus.service.FallbackObject):
    @dbus.service.method(session, in_signature='', out_signature='',
                         path_keyword='handle', sender_keyword='sender')
    def Close(self, handle=None, sender=None):
        if handle not in sessions:
            raise dbus.exceptions.DBusException('closed', name='org.freedesktop.DBus.Error.UnknownObject')
        assert sessions.pop(handle)[0] == sender
        session_closed.set()


class Mock(dbus.service.FallbackObject):
    @dbus.service.method('org.freedesktop.DBus.Properties', in_signature='s',
                         out_signature='a{sv}')
    def GetAll(self, name):
        assert name == cast
        return {'version': dbus.UInt32(5), 'AvailableSourceTypes': dbus.UInt32(3),
                'AvailableCursorModes': dbus.UInt32(7), 'private': True}

    @dbus.service.method(cast, in_signature='a{sv}', out_signature='o',
                         sender_keyword='sender', connection_keyword='connection')
    def CreateSession(self, options, sender=None, connection=None):
        token = options['session_handle_token']
        assert token != 'local'
        remote = path + '/session/' + sender[1:].replace('.', '_') + '/' + token
        sessions[remote] = (sender, None)
        return respond(connection, sender, options, {'session_handle': remote})

    @dbus.service.method(cast, in_signature='oa{sv}', out_signature='o',
                         sender_keyword='sender', connection_keyword='connection')
    def SelectSources(self, remote, options, sender=None, connection=None):
        assert sessions[remote][0] == sender
        assert options['types'] == 3 and not options['multiple'] and options['cursor_mode'] == 2
        selections.append((options.get('persist_mode'), options.get('restore_token')))
        return respond(connection, sender, options, {})

    @dbus.service.method(cast, in_signature='osa{sv}', out_signature='o',
                         sender_keyword='sender', connection_keyword='connection')
    def Start(self, remote, mode, options, sender=None, connection=None):
        assert sessions[remote][0] == sender
        sessions[remote] = (sender, mode)
        if mode == 'dismiss':
            handle = respond(connection, sender, options, {'private': True}, status=1)
            sessions.pop(remote)
            signal = dbus.lowlevel.SignalMessage(remote, session, 'Closed')
            signal.set_destination(sender)
            signal.append({}, signature='a{sv}')
            connection.send_message(signal)
            session_closed.set()
            return handle
        if mode == 'cancel':
            handle = path + '/request/' + sender[1:].replace('.', '_') + '/' + options['handle_token']
            pending[handle] = sender
            return handle
        streams = dbus.Array([(42, {'size': (640, 480), 'source_type': dbus.UInt32(1),
                                    'private': 'secret'})], signature='(ua{sv})')
        return respond(connection, sender, options, {'streams': streams, 'private': True,
                                                     'restore_token': 'issued_' + mode})

    @dbus.service.method(cast, in_signature='oa{sv}', out_signature='h',
                         sender_keyword='sender', connection_keyword='connection')
    def OpenPipeWireRemote(self, remote, options, sender=None, connection=None):
        owner, mode = sessions[remote]
        assert owner == sender and not options
        if mode == 'invalid_fd':
            with open('/dev/null', 'rb') as file:
                return dbus.types.UnixFd(file.fileno())
        if mode in ('host_close', 'lost'):
            def stop():
                sessions.pop(remote)
                if mode == 'lost':
                    connection.release_name(service)
                else:
                    signal = dbus.lowlevel.SignalMessage(remote, session, 'Closed')
                    signal.set_destination(sender)
                    signal.append({}, signature='a{sv}')
                    connection.send_message(signal)
                session_closed.set()
                return False
            GLib.idle_add(stop)
        writer, reader = socket.socketpair()
        with writer, reader:
            writer.sendall(b'ok')
            return dbus.types.UnixFd(reader.fileno())

    @dbus.service.method('org.freedesktop.host.portal.Registry', in_signature='sa{sv}',
                         out_signature='', sender_keyword='sender')
    def Register(self, app, options, sender=None):
        assert sender not in registered and not options
        registered[sender] = app
        if app == 'rejected':
            raise dbus.exceptions.DBusException('refused', name='org.freedesktop.portal.Error.Failed')

    @dbus.service.method('org.freedesktop.portal.Screenshot', in_signature='sa{sv}',
                         out_signature='o', sender_keyword='sender', connection_keyword='connection')
    def PickColor(self, mode, options, sender=None, connection=None):
        token = options['handle_token']
        assert token != 'local' and set(options) == {'handle_token'}
        handle = path + '/request/' + sender[1:].replace('.', '_') + '/' + token
        calls.append((mode, sender, registered.get(sender)))
        if mode == 'lost':
            connection.release_name(service)
        elif mode in ('close', 'disconnect'):
            pending[handle] = sender
        else:
            # Exercise the race where the signal precedes the method reply.
            signal = dbus.lowlevel.SignalMessage(handle, request, 'Response')
            signal.set_destination(sender)
            if mode == 'descriptor':
                signal.append(0, {'color': dbus.types.UnixFd(1)}, signature='ua{sv}')
            elif mode == 'cancelled':
                signal.append(1, {'unrelated': 'private'}, signature='ua{sv}')
            else:
                signal.append(0, {'color': (0.25, 0.5, 1.0), 'unrelated': 'private'}, signature='ua{sv}')
            connection.send_message(signal)
        return handle

    @dbus.service.method('org.freedesktop.portal.Screenshot', in_signature='sa{sv}',
                         out_signature='o', sender_keyword='sender', connection_keyword='connection')
    def Screenshot(self, mode, options, sender=None, connection=None):
        token = options.pop('handle_token')
        expected = {'interactive': True, 'modal': False}
        if mode == 'automatic':
            expected = {}
        if mode == 'explicit':
            expected = {'interactive': False}
        assert options == expected, options
        handle = path + '/request/' + sender[1:].replace('.', '_') + '/' + token
        signal = dbus.lowlevel.SignalMessage(handle, request, 'Response')
        signal.set_destination(sender)
        signal.append(int(mode == 'cancel'), {'uri': files[mode].as_uri()}, signature='ua{sv}')
        connection.send_message(signal)
        return handle

    @dbus.service.method(request, in_signature='', out_signature='',
                         path_keyword='handle', sender_keyword='sender')
    def Close(self, handle=None, sender=None):
        assert pending.pop(handle) == sender
        closed.set()


def serve():
    bus = dbus.SessionBus(private=True)
    obj = Mock(bus, path)
    obj.session_close = SessionClose(bus, path + "/session")
    assert bus.request_name(service) == dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER
    return bus, obj


command = [launcher, '-a', 'colorpick', '-b', root + '/box', '-z', 'picker']
environment = dict(os.environ, HOME=root + '/home', XDG_RUNTIME_DIR=root + '/run',
                   WAYLAND_DISPLAY='wayland-0')


def run(mode, app='original'):
    args = command + (['--desktop', app + '.desktop'] if app else [])
    subprocess.run(args + ['/usr/bin/python3', '-c', client, limit, mode],
                   env=environment, timeout=timeout * 2, check=True)


home = Path(root) / 'home'
files = {
    'mirror': home / 'Shots/a #.png',
    'shared': home / 'shared/read only.png',
    'outside': Path(root) / 'local.png',
    'escape': home / 'escape/escape.png',
    'shadow': home / 'shadow/blocked.png',
    'cancel': home / 'Shots/cancelled.png',
    'automatic': home / 'automatic.png',
    'explicit': home / 'explicit.png',
}
for source in files.values():
    source.parent.mkdir(parents=True, exist_ok=True)
    source.write_text('host screenshot')
(home / 'alias').symlink_to(home / 'shared')
files['alias'] = home / 'alias/read only.png'
files['symlink'] = home / 'symlink.png'
files['symlink'].symlink_to(files['mirror'])
(home / '.config').mkdir()
(home / '.config/user-dirs.dirs').write_text('XDG_PICTURES_DIR="$HOME/Изображения"\n')

loop = GLib.MainLoop()
thread = threading.Thread(target=loop.run, daemon=True)
thread.start()
owner = subprocess.Popen(command + ['sh', '-c', 'echo ready; read end'], env=environment,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
try:
    assert select.select([owner.stdout], [], [], timeout)[0] and owner.stdout.readline() == b'ready\n'
    mismatch = subprocess.run([launcher, '-a', 'screenshot', *command[3:], 'true'],
                              capture_output=True, timeout=timeout, env=environment)
    assert mismatch.returncode and b'-a colorpick' in mismatch.stderr
    run('absent')
    host, mock = serve()
    run('rejected', 'rejected')
    assert not calls and list(registered.values()) == ['rejected']
    run('first')
    run('second')
    run('other', 'editor')
    run('anonymous', None)
    assert [app for _, _, app in calls] == ['original', 'original', 'editor', None], calls
    assert calls[0][1] == calls[1][1] and len({sender for _, sender, _ in calls}) == 3
    for mode in ('close', 'disconnect'):
        closed.clear()
        run(mode)
        assert closed.wait(timeout) and not pending
    run('cancelled')
    run('descriptor')
    previous = host, mock
    run('lost')
    host, mock = serve()
    run('replacement')
    assert calls[-1][1] != calls[0][1] and calls[-1][2] == 'original'
    # Different spellings of the same grant share a named sandbox.
    named = [launcher, '-b', root + '/screens', '-z', 'same', '-a']
    holding = subprocess.Popen(named + ['screenshot,colorpick,screencast', 'sh', '-c',
                                        'echo ready; read end'], env=environment,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        assert select.select([holding.stdout], [], [], timeout)[0]
        assert holding.stdout.readline() == b'ready\n'
        subprocess.run(named + ['screenshot,screencast', 'true'], env=environment, timeout=timeout, check=True)
        stronger = subprocess.run(named + ['screenshot:noninteractive,screencast', 'true'],
                                  env=environment, timeout=timeout, capture_output=True)
        assert stronger.returncode and b'screenshot:noninteractive' in stronger.stderr
        persistent = subprocess.run(named + ['screenshot,screencast:persistent', 'true'],
                                    env=environment, timeout=timeout, capture_output=True)
        assert persistent.returncode and b'screencast:persistent' in persistent.stderr
    finally:
        holding.communicate(b'end\n', timeout=timeout)
    def share(mode, token='', expected=None, persist=1, app='browser', grant='screencast'):
        session_closed.clear()
        before = len(selections)
        args = [launcher, '-b', root + '/share', '-a', grant, '--desktop', app + '.desktop']
        subprocess.run(args + ['/usr/bin/python3', '-c', cast_client, limit, mode, token],
                       env=environment, timeout=timeout * 2, check=True)
        assert selections[before:] == [(persist, expected)], (mode, selections)
        assert session_closed.wait(timeout) and not sessions, mode

    running = subprocess.Popen([launcher, '-b', root + '/share', '-a', 'screencast',
                                'sh', '-c', 'echo ready; read end'], env=environment,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        assert select.select([running.stdout], [], [], timeout)[0]
        assert running.stdout.readline() == b'ready\n'
        share('disconnect', 'foreign')
        share('other', 'issued_disconnect', app='other')
        share('restored', 'issued_disconnect', 'issued_disconnect')
        share('replay', 'issued_disconnect')
        share('rotated', 'issued_restored', 'issued_restored')
        share('zero', persist=0)
        share('omitted', persist=None)
        share('dismiss')
        share('cancel')
        assert not pending
        share('invalid_fd')
        share('host_close')
        # Even the same bus peer acquiring the service again starts a fresh scope.
        host.release_name(service)
        host.request_name(service)
        share('reacquired', 'issued_host_close')
        share('lost')
        lost_host = host, mock
        host, mock = serve()
        share('after_loss', 'issued_lost')
    finally:
        running.communicate(b'end\n', timeout=timeout)
    share('fresh_box', 'issued_after_loss')
    share('persistent', 'previous', 'previous', 2, grant='screencast:persistent,screencast')
    for mode, grant in [('interactive', 'screenshot,colorpick'), ('noninteractive', 'screenshot:noninteractive')]:
        args = [launcher, '-s', '-a', grant, '-b', root + '/screens', '-r', str(home / 'alias')]
        subprocess.run(args + ['/usr/bin/python3', '-c', screenshot_client, limit, mode],
                       timeout=timeout * 2, env=environment, check=True)
    assert all(source.read_text() == 'host screenshot' for source in files.values())
    assert not (home / 'shared/escape.png').exists()
finally:
    owner.terminate()
    owner.wait(timeout=timeout)
    loop.quit()
    thread.join(timeout)
assert owner.returncode != 0
runtime = Path(environment['XDG_RUNTIME_DIR'])
assert not list(runtime.glob('sandpad-bus-*'))

# Test both UID mappings with a client that sends its numeric UID to EXTERNAL.
probe = "import dbus; assert dbus.SessionBus().get_name_owner('org.freedesktop.portal.Desktop')"
for flags in (['--root'], ['-Z']):
    subprocess.run(command + ['-a', 'mediactl'] + flags + ['/usr/bin/python3', '-c', probe],
                   env=environment, timeout=timeout, check=True)

# A local failure must leave the app blocked, including a named launch.
broken = Path(root) / 'dbus-daemon'
broken.symlink_to('/bin/false')
bad = dict(environment, PATH=root + ':' + environment['PATH'])
failed = subprocess.run(command + ['echo', 'started'], env=bad, timeout=timeout,
                        capture_output=True)
assert failed.returncode != 0 and not failed.stdout, failed
assert b'private session bus did not start' in failed.stderr, failed.stderr
