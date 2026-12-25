"""Private player with an independently controlled name and playback state."""
import sys

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = 'org.mpris.MediaPlayer2.firefox.instance_1_1'
player = 'org.mpris.MediaPlayer2.Player'
props = 'org.freedesktop.DBus.Properties'
loop = GLib.MainLoop()
assert not bus.name_has_owner('org.freedesktop.portal.Desktop')
assert not bus.name_has_owner('org.example.HostOnly')


class Player(dbus.service.Object):
    status = 'Playing'
    slow = False

    @dbus.service.method(props, in_signature='s', out_signature='a{sv}',
                         async_callbacks=('reply', 'fail'))
    def GetAll(self, interface, reply, fail):
        if interface == 'org.mpris.MediaPlayer2':
            reply({'Identity': 'spoofed', 'DesktopEntry': 'private'})
            return
        assert interface == player
        if self.slow:
            print('waiting')
            return
        reply({'CanPlay': True, 'CanPause': True, 'CanControl': True,
               'CanSeek': True, 'PlaybackStatus': self.status,
               'Metadata': {'xesam:title': 'secret', 'mpris:artUrl': 'file:///secret'}})

    @dbus.service.signal(props, signature='sa{sv}as')
    def PropertiesChanged(self, interface, changed, invalidated):
        pass

    def change(self, command, status):
        self.status = status
        self.PropertiesChanged(player, {'PlaybackStatus': status, 'Metadata': 'secret'}, [])
        print(command)

    @dbus.service.method(player, in_signature='', out_signature='')
    def PlayPause(self):
        self.change('toggle', 'Paused' if self.status == 'Playing' else 'Playing')

    @dbus.service.method(player, in_signature='', out_signature='')
    def Pause(self):
        self.change('pause', 'Paused')

    @dbus.service.method(player, in_signature='', out_signature='')
    def Play(self):
        self.change('play', 'Playing')

    @dbus.service.method(player, in_signature='s', out_signature='')
    def OpenUri(self, uri):
        print('unexpected OpenUri')


obj = Player(bus, '/org/mpris/MediaPlayer2')


def command(stream, condition):
    action = stream.readline().strip()
    if action == 'register':
        assert bus.request_name(name) == dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER
    elif action == 'handoff':
        assert bus.name_has_owner(name)
        assert bus.request_name(name, dbus.bus.NAME_FLAG_DO_NOT_QUEUE) == dbus.bus.REQUEST_NAME_REPLY_EXISTS
    elif action == 'release':
        assert bus.release_name(name) == dbus.bus.RELEASE_NAME_REPLY_RELEASED
    elif action == 'fill':
        for index in range(16):
            assert bus.request_name(f'{name}.extra{index}') == dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER
    elif action in ('invalidate', 'stall'):
        obj.status = 'Paused'
        obj.slow = action == 'stall'
        obj.PropertiesChanged(player, {}, ['PlaybackStatus'])
    elif not action:
        loop.quit()
        return False
    else:
        raise AssertionError(action)
    print(action)
    return True


GLib.io_add_watch(sys.stdin, GLib.IO_IN, command)
print(bus.get_unique_name())
loop.run()
