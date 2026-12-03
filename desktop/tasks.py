"""Read-only process metrics and desktop-entry application lifecycle."""
import os
from pathlib import Path
import shutil
import signal
import time
from gi.repository import Gio, GLib

CLK = os.sysconf('SC_CLK_TCK')
PAGE = os.sysconf('SC_PAGE_SIZE')
# Apps that provide settings, terminal or tooling still launch through their installed desktop entries.
# Task termination is scoped to the logged-in user and uses a pidfd.
PROTECTED = {'bash','sh','zsh','fish','systemd','konsole','kgx','kitty','alacritty',
             'sudo','pkexec','dbus-daemon','dbus-broker','plasmashell','kwin_wayland','kwin_x11','Xwayland'}


def catalog():
    found = {}
    for app in Gio.AppInfo.get_all():
        identifier = app.get_id()
        if identifier and len(identifier.encode())<=180 and app.should_show() and identifier.endswith('.desktop'):
            found[identifier] = app
    return found


def entry_exe(app):
    command = app.get_executable() or ''
    executable = shutil.which(command)
    return os.path.realpath(executable) if executable else None


def read_process(folder):
    if folder.stat().st_uid != os.getuid():
        return None
    record = (folder/'stat').read_text(errors='replace')
    name, rest = record[record.index('(')+1:].rsplit(')',1)
    fields = rest.split()
    if fields[0] in ('Z','X'):
        return None
    try:
        exe = os.readlink(folder/'exe')
    except OSError:
        exe = ''
    return dict(pid=int(folder.name),name=name[:100],exe=exe,start=int(fields[19]),
                ticks=int(fields[11])+int(fields[12]),rss=max(0,int(fields[21]))*PAGE)


class TaskManager:
    def __init__(self):
        self.previous = {}

    def snapshot(self):
        apps = catalog()
        paths = {path for app in apps.values() if (path := entry_exe(app))}
        now = time.monotonic()
        current, rows, running = {}, [], set()
        for folder in Path('/proc').iterdir():
            if not folder.name.isdecimal():
                continue
            try:
                proc = read_process(folder)
            except (OSError,ValueError,IndexError):
                continue
            if proc is None:
                continue
            key = (proc['pid'],proc['start'])
            old = self.previous.get(key)
            cpu = None if old is None else round(max(0,(proc['ticks']-old[0])/CLK/(now-old[1])*100),1)
            current[key] = (proc['ticks'],now)
            exe = proc.pop('exe')
            proc.pop('ticks')
            if exe in paths:
                running.add(exe)
            proc.update(cpu=cpu,stoppable=self.can_stop(proc,exe))
            rows.append(proc)
        self.previous = current
        rows.sort(key=lambda proc:(-(proc['cpu'] or 0),-proc['rss'],proc['pid']))
        installed = sorted((dict(id=i,name=app.get_display_name()[:100],running=entry_exe(app) in running)
                            for i,app in apps.items()),key=lambda a:a['name'].casefold())
        return {'processes':rows[:200],'total':len(rows),'apps':installed[:200]}

    def can_stop(self,proc,exe):
        basename = Path(exe).name
        return (bool(exe) and proc['pid'] not in (os.getpid(),os.getppid()) and basename not in PROTECTED and
                not basename.startswith(('xdg-desktop-portal','flatpak','bwrap','systemd-','kwin_','dbus-')))

    def launch(self,identifier):
        app = catalog().get(identifier) if isinstance(identifier,str) else None
        try:
            if app and app.launch([],None):
                return
        except GLib.Error:
            pass
        raise ValueError('Nie można uruchomić tej aplikacji.')

    def stop(self,pid,start,force=False):
        if type(pid) is not int or pid<2 or type(start) is not int or type(force) is not bool:
            raise ValueError('Nieprawidłowy identyfikator procesu.')
        folder = Path('/proc')/str(pid)
        try:
            fd = os.pidfd_open(pid)
            try:
                proc = read_process(folder)
                if (not proc or proc['start'] != start or not self.can_stop(proc,proc['exe'])):
                    raise ValueError('Proces jest chroniony, zakończony lub zmienił tożsamość.')
                signal.pidfd_send_signal(fd,signal.SIGKILL if force else signal.SIGTERM)
            finally:
                os.close(fd)
        except ProcessLookupError:
            raise ValueError('Proces został już zamknięty.') from None
