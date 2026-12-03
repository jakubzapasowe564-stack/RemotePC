import os
import shutil
import signal
import subprocess
from pathlib import Path
from input_portal import Portal
from tasks import TaskManager
from hardware import device_info
import threading
import selectors
import time

APPS={'dolphin':('Pliki · Dolphin','org.kde.dolphin'),'kcalc':('Kalkulator','org.kde.kcalc'),
      'kwrite':('Edytor tekstu','org.kde.kwrite'),'kate':('Kate','org.kde.kate'),
      'okular':('Czytnik dokumentów','org.kde.okular'),'systemsettings':('Ustawienia systemu','systemsettings')}


class Desktop:
    def __init__(self,path):
        self.portal=Portal(path)
        self.ram_file=path/'ram-inventory.json'
        self.tasks=TaskManager()
        self.tasks_lock=threading.Lock()

    def running(self, app):
        exe=shutil.which(app)
        if not exe:
            return []
        canonical=os.path.realpath(exe)
        found=[]
        for entry in Path('/proc').iterdir():
            if entry.name.isdecimal():
                try:
                    if entry.stat().st_uid==os.getuid() and os.readlink(entry/'exe')==canonical:
                        found.append(int(entry.name))
                except OSError:
                    continue
        return found

    def command(self,op,req):
        if op=='deviceInfo':
            return device_info(self.ram_file)
        if op=='tasks':
            with self.tasks_lock:
                return self.tasks.snapshot()
        if op=='launchEntry':
            self.tasks.launch(req.get('id'))
            return {}
        if op=='terminate':
            self.tasks.stop(req.get('pid'),req.get('start'),req.get('force',False))
            return {}
        if op=='apps':
            return {'apps':[{'id':k,'name':v[0],'running':bool(self.running(k))} for k,v in APPS.items() if shutil.which(k)]}
        if op in ('launch','stop'):
            app=req.get('id')
            if app not in APPS or not shutil.which(app):
                raise ValueError('Aplikacja niedostępna.')
            if op=='launch':
                subprocess.run(['gtk-launch',APPS[app][1]],check=True,timeout=5,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            else:
                for pid in self.running(app):
                    try:
                        fd=os.pidfd_open(pid)
                        try:
                            if os.readlink(f'/proc/{pid}/exe')==os.path.realpath(shutil.which(app)):
                                signal.pidfd_send_signal(fd,signal.SIGTERM)
                        finally:
                            os.close(fd)
                    except ProcessLookupError:
                        continue
        elif op in ('move','click'):
            self.portal.send(op,req)
        elif op in ('clipSet','paste'):
            value=req.get('text')
            if not isinstance(value,str) or len(value.encode())>48000:
                raise ValueError('Limit tekstu to 48 kB.')
            subprocess.run(['wl-copy','--type','text/plain;charset=utf-8'],input=value.encode(),check=True,
                           timeout=3,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            if op=='paste':
                self.portal.send(op,{})
        elif op in ('clipGet','clipWatch'):
            value=bytearray()
            with subprocess.Popen(['wl-paste','--no-newline','--type','text'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL) as reader:
                with selectors.DefaultSelector() as selector:
                    selector.register(reader.stdout,selectors.EVENT_READ)
                    deadline=time.monotonic()+3
                    while len(value)<=48000:
                        if not selector.select(max(0,deadline-time.monotonic())):
                            reader.kill()
                            break
                        chunk=os.read(reader.stdout.fileno(),min(4096,48001-len(value)))
                        if not chunk:
                            break
                        value.extend(chunk)
                    if len(value)>48000:
                        reader.kill()
                try:
                    ok=reader.wait(timeout=1)==0 and len(value)<=48000
                except subprocess.TimeoutExpired:
                    reader.kill()
                    ok=False
            if not ok:
                if op=='clipWatch':
                    return {}
                raise ValueError('Brak tekstu w schowku PC lub przekroczono limit 48 kB.')
            text=value.decode()
            return {} if op=='clipWatch' and text==req.get('previous') else {'text':text}
        elif op=='power':
            mode={'shutdown':'poweroff','sleep':'suspend','restart':'reboot'}.get(req.get('mode'))
            if not mode:
                raise ValueError('Nieznana akcja zasilania.')
            subprocess.run(['systemctl','--no-ask-password',mode],timeout=6,check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        else:
            raise ValueError('Nieznana operacja.')
        return {}
