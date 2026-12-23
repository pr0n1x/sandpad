"""Check actual sandbox paths and portal policy using mock host results."""
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit
import dbus
import dbus.mainloop.glib
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
loop = GLib.MainLoop()
responses = {}
timeout = int(sys.argv[1])
home = Path.home()


def receive(status, result, path=None):
    responses[path] = status, result
    loop.quit()


bus.add_signal_receiver(receive, 'Response', 'org.freedesktop.portal.Request', path_keyword='path')


def take(mode, options, denied=False):
    try:
        handle = bus.call_blocking('org.freedesktop.portal.Desktop', '/org/freedesktop/portal/desktop',
                                   'org.freedesktop.portal.Screenshot', 'Screenshot', 'sa{sv}',
                                   (mode, options), timeout=timeout)
    except dbus.DBusException as error:
        assert denied and error.get_dbus_name() == 'org.freedesktop.portal.Error.NotAllowed', error
        return None
    assert not denied
    timer = GLib.timeout_add_seconds(timeout, loop.quit)
    loop.run()
    assert handle in responses
    GLib.source_remove(timer)
    status, result = responses.pop(handle)
    if mode in ('escape', 'shadow', 'symlink'):
        assert status == 2 and not result, (mode, status, result)
        return None
    if mode == 'cancel':
        assert status == 1 and not result
        return None
    assert status == 0 and list(result) == ['uri'], (mode, status, result)
    uri = result['uri']
    assert uri.startswith('file:///') and ' ' not in uri and '#' not in uri
    file = Path(unquote(urlsplit(uri).path))
    assert file.read_text() == 'host screenshot', file
    return file


if sys.argv[2] == 'noninteractive':
    assert take('automatic', {}).name == 'automatic.png'
    assert take('explicit', {'interactive': False}).name == 'explicit.png'
    sys.exit(0)

take('missing', {}, True)
take('false', {'interactive': False}, True)
take('wrong_type', {'interactive': 'true'}, True)
interactive = {'interactive': True, 'modal': False}
shots = home / 'Shots'
shots.mkdir()
(shots / 'a #.png').write_text('kept')
(shots / 'a # (1).png').write_text('also kept')
assert take('mirror', interactive) == shots / 'a # (2).png'
assert (shots / 'a #.png').read_text() == 'kept'
assert (shots / 'a # (1).png').read_text() == 'also kept'
assert take('shared', interactive) == home / 'shared/read only.png'
assert take('alias', interactive) == home / 'alias/read only.png'
assert take('outside', interactive) == home / 'Изображения/Screenshots/local.png'
config = home / '.config/user-dirs.dirs'
config.parent.mkdir(exist_ok=True)
config.write_text('XDG_PICTURES_DIR="$HOME/My Images"\n')
assert take('outside', interactive) == home / 'My Images/Screenshots/local.png'
(home / 'escape').symlink_to(home / 'shared')
take('escape', interactive)
take('symlink', interactive)
(home / 'shadow').write_text('obstruction')
take('shadow', interactive)
take('cancel', interactive)
assert not (shots / 'cancelled.png').exists()
