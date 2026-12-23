"""Two private peers sharing a sandbox. Only the creator owns the session."""
import socket
import sys
import dbus
import dbus.mainloop.glib
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
timeout = int(sys.argv[1])
mode, token = sys.argv[2:]
service = 'org.freedesktop.portal.Desktop'
path = '/org/freedesktop/portal/desktop'
cast = 'org.freedesktop.portal.ScreenCast'
session = 'org.freedesktop.portal.Session'
request = 'org.freedesktop.portal.Request'
properties = 'org.freedesktop.DBus.Properties'
client = dbus.SessionBus(private=True)
client.set_exit_on_disconnect(False)
other = dbus.SessionBus(private=True)
loop = GLib.MainLoop()
responses, observed, closures = {}, [], []


def call(bus, method, signature='', args=(), interface=cast, obj=path):
    return bus.call_blocking(service, obj, interface, method, signature, args, timeout=timeout)


def denied(*args):
    try:
        call(*args)
    except dbus.DBusException as error:
        assert error.get_dbus_name() == 'org.freedesktop.portal.Error.NotAllowed', error
    else:
        raise AssertionError('unauthorized portal call accepted')


def response(status, result, path=None):
    responses[path] = status, result
    loop.quit()


def closed(details, path=None):
    closures.append(path)
    loop.quit()


def wait_until(done):
    expired = []

    def expire():
        expired.append(True)
        loop.quit()
        return False

    timer = GLib.timeout_add_seconds(timeout, expire)
    while not done() and not expired:
        loop.run()
    assert not expired, (responses, closures)
    GLib.source_remove(timer)


def invoke(method, signature, *args):
    args[-1]['handle_token'] = method
    handle = call(client, method, signature, args)
    assert handle == path + '/request/' + client.get_unique_name()[1:].replace('.', '_') + '/' + method
    if mode == 'cancel' and method == 'Start':
        denied(other, 'Close', '', (), request, handle)
        call(client, 'Close', '', (), request, handle)
        return {}
    wait_until(lambda: handle in responses)
    status, result = responses.pop(handle)
    if mode == 'dismiss' and method == 'Start':
        assert status == 1 and not result, (status, result)
        wait_until(lambda: local in closures)
        return {}
    assert status == 0, (method, status)
    return result


client.add_signal_receiver(response, 'Response', request, path_keyword='path')
client.add_signal_receiver(closed, 'Closed', session, path_keyword='path')
other.add_signal_receiver(lambda *args: observed.append(args), 'Response', request)
other.add_signal_receiver(lambda *args: observed.append(args), 'Closed', session)
assert call(client, 'Get', 'ss', (cast, 'version'), properties) == 5
assert call(client, 'GetAll', 's', (cast,), properties) == {
    'version': 5, 'AvailableCursorModes': 7, 'AvailableSourceTypes': 3}
xml = call(client, 'Introspect', '', (), 'org.freedesktop.DBus.Introspectable')
assert cast in xml and 'org.freedesktop.portal.Screenshot' not in xml
denied(client, 'Screenshot', 'sa{sv}', ('', {'interactive': True}), 'org.freedesktop.portal.Screenshot')
denied(client, 'PickColor', 'sa{sv}', ('', {}), 'org.freedesktop.portal.Screenshot')
denied(client, 'CreateSession', 'a{sv}', ({'unrelated': True},))
result = invoke('CreateSession', 'a{sv}', {'session_handle_token': 'local'})
local = result['session_handle']
assert local == path + '/session/' + client.get_unique_name()[1:].replace('.', '_') + '/local'
denied(other, 'Close', '', (), session, local)
denied(other, 'Start', 'osa{sv}', (local, '', {}))
denied(other, 'SelectSources', 'oa{sv}', (local, {}))
denied(client, 'OpenPipeWireRemote', 'oa{sv}', (local, {}))
denied(client, 'SelectSources', 'oa{sv}', (local, {'persist_mode': '2'}))
options = {'types': dbus.UInt32(3), 'multiple': False, 'cursor_mode': dbus.UInt32(2)}
if mode != 'omitted':
    options['persist_mode'] = dbus.UInt32(0 if mode == 'zero' else 2)
if token:
    options['restore_token'] = token
assert not invoke('SelectSources', 'oa{sv}', local, options)
denied(client, 'SelectSources', 'oa{sv}', (local, {}))
result = invoke('Start', 'osa{sv}', local, mode, {})
if mode not in ('cancel', 'dismiss'):
    assert result['streams'] == [(42, {'size': (640, 480), 'source_type': 1})], result
    assert 'private' not in result
    if mode in ('zero', 'omitted'):
        assert 'restore_token' not in result
    else:
        assert result['restore_token'] == 'issued_' + mode
    denied(other, 'OpenPipeWireRemote', 'oa{sv}', (local, {}))
    if mode == 'invalid_fd':
        try:
            call(client, 'OpenPipeWireRemote', 'oa{sv}', (local, {}))
        except dbus.DBusException as error:
            assert error.get_dbus_name() == 'org.freedesktop.portal.Error.Failed', error
        else:
            raise AssertionError('ordinary descriptor exposed as a stream')
    else:
        fd = call(client, 'OpenPipeWireRemote', 'oa{sv}', (local, {}))
        with socket.socket(fileno=fd.take()) as remote:
            remote.settimeout(timeout)
            assert remote.recv(2) == b'ok'
    if mode in ('host_close', 'lost', 'invalid_fd'):
        wait_until(lambda: local in closures)
    elif mode == 'disconnect':
        client.close()
    else:
        call(client, 'Close', '', (), session, local)
other.get_name_owner(service)
context = GLib.MainContext.default()
while context.pending():
    context.iteration(False)
assert not observed, observed
