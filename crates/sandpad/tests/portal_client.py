"""Run inside bwrap with two independent connections to the private bus."""
import sys
import dbus
import dbus.mainloop.glib
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
service = 'org.freedesktop.portal.Desktop'
path = '/org/freedesktop/portal/desktop'
capture = 'org.freedesktop.portal.Screenshot'
request = 'org.freedesktop.portal.Request'
denied = 'org.freedesktop.portal.Error.NotAllowed'
driver = 'org.freedesktop.DBus'
driver_path = '/org/freedesktop/DBus'
timeout = int(sys.argv[1])
mode = sys.argv[2]
client = dbus.SessionBus(private=True)
other = dbus.SessionBus(private=True)


def call(bus, interface, method, signature='', args=(), obj=path):
    return bus.call_blocking(service, obj, interface, method, signature, args, timeout=timeout)


def expect_error(name, function, *args):
    try:
        function(*args)
    except dbus.DBusException as error:
        assert error.get_dbus_name() == name, error
    else:
        raise AssertionError(f'{args} succeeded')


assert client.get_name_owner(service) == other.get_name_owner(service)
assert other.request_name(service, 6) == dbus.bus.REQUEST_NAME_REPLY_EXISTS
expect_error(driver + '.Error.AccessDenied', other.call_blocking, driver, driver_path,
             driver + '.Monitoring', 'BecomeMonitor', 'asu', ([], 0))
assert call(client, driver + '.Properties', 'Get', 'ss', (capture, 'version')) == 2
expect_error(denied, call, client, driver + '.Properties', 'GetAll', 's',
             ('org.freedesktop.portal.ScreenCast',))
expect_error(denied, call, client, capture, 'Screenshot', 'sa{sv}', ('', {'interactive': True}))
expect_error(denied, call, client, 'org.freedesktop.portal.RemoteDesktop', 'CreateSession')
expect_error(denied, call, client, capture, 'PickColor', 'sa{sv}', ('', {'extra': True}))
expect_error(denied, call, client, capture, 'PickColor', 'sa{sv}',
             ('', {'handle_token': dbus.types.UnixFd(1)}))

loop = GLib.MainLoop()
responses, observed = [], []


def receive(status, result, path=None):
    responses.append((path, status, result))
    loop.quit()


client.add_signal_receiver(receive, 'Response', request, path_keyword='path')
other.add_signal_receiver(lambda *args: observed.append(args), 'Response', request)
other.add_match_string("type='signal',interface='org.freedesktop.portal.Request',eavesdrop='true'")
args = (mode, {'handle_token': 'local'})
if mode in ('absent', 'rejected'):
    expect_error('org.freedesktop.portal.Error.Failed', call, client, capture,
                 'PickColor', 'sa{sv}', args)
    sys.exit(0)

handle = call(client, capture, 'PickColor', 'sa{sv}', args)
assert handle == path + '/request/' + client.get_unique_name()[1:].replace('.', '_') + '/local'
expect_error(denied, call, other, request, 'Close', '', (), handle)
if mode == 'close':
    call(client, request, 'Close', obj=handle)
elif mode == 'disconnect':
    client.close()
else:
    GLib.timeout_add_seconds(timeout, loop.quit)
    loop.run()
    if mode in ('lost', 'descriptor'):
        assert responses == [(handle, 2, {})], responses
    elif mode == 'cancelled':
        assert responses == [(handle, 1, {})], responses
    else:
        assert responses == [(handle, 0, {'color': (0.25, 0.5, 1.0)})], responses
    # Round trip before draining pending notifications on the observer.
    other.get_name_owner(service)
    context = GLib.MainContext.default()
    while context.pending():
        context.iteration(False)
    assert not observed, observed
