#!/usr/bin/python3
import fcntl
import ipaddress
import json
import os
import re
import signal
from pathlib import Path
import subprocess
import sys
import threading
import time

from PySide6.QtCore import QStandardPaths, QTimer, Qt
from PySide6.QtGui import QIcon
from PySide6.QtWidgets import QApplication,QFileDialog,QLabel,QMenu,QMessageBox,QPushButton,QSystemTrayIcon,QVBoxLayout,QWidget
from backend import Host, PORT, serve, store
from hardware import parse_ram
from desktop_actions import Desktop


def network():
    routes=json.loads(subprocess.check_output(['ip','-j','-4','route','show','default']))
    for route in sorted(routes,key=lambda item:item.get('metric',0)):
        dev=route['dev']
        addresses=json.loads(subprocess.check_output(['ip','-j','-4','addr','show','dev',dev]))
        for address in addresses[0]['addr_info']:
            interface=ipaddress.ip_interface(f"{address['local']}/{address['prefixlen']}")
            if interface.ip.is_private and address['prefixlen']>=8:
                return dev,str(interface.ip),str(interface.network)
    raise RuntimeError('Połącz komputer z siecią lokalną.')


def wake_target():
    connections = subprocess.check_output(['nmcli','-t','-f','UUID,TYPE,DEVICE','connection','show','--active'],text=True,timeout=4)
    for row in connections.splitlines():
        ident,kind,dev = row.split(':',2)
        if kind not in ('802-3-ethernet','ethernet') or not re.fullmatch(r'[A-Za-z0-9._-]+',dev):
            continue
        addresses = json.loads(subprocess.check_output(['ip','-j','-4','addr','show','dev',dev],timeout=4))
        for address in addresses[0]['addr_info']:
            if address.get('broadcast') and address.get('scope')=='global':
                mac=(Path('/sys/class/net')/dev/'address').read_text().strip()
                if re.fullmatch(r'(?:[0-9a-f]{2}:){5}[0-9a-f]{2}',mac):
                    return ident,dev,{'mac':mac,'broadcast':address['broadcast']}
    return None


class Window(QWidget):
    def __init__(self,host,marker):
        super().__init__()
        self.host,self.marker=host,marker
        self.setWindowTitle('RemotePC')
        self.resize(490,535)
        layout=QVBoxLayout(self)
        layout.setContentsMargins(26,22,26,22)
        title=QLabel('RemotePC');title.setStyleSheet('font-size:30px;font-weight:650;color:#ff9862')
        layout.addWidget(title)
        self.status=QLabel();layout.addWidget(self.status)
        self.code=QLabel();self.code.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.code.setStyleSheet('font: bold 21px monospace; padding: 10px 0;')
        layout.addWidget(self.code)
        self.details=QLabel();self.details.setWordWrap(True);layout.addWidget(self.details)
        self.input_status=QLabel();self.input_status.setWordWrap(True);layout.addWidget(self.input_status)
        self.folder_status=QLabel();self.folder_status.setWordWrap(True);self.folder_status.setTextFormat(Qt.PlainText);layout.addWidget(self.folder_status)
        for label,cb in [('Pokaż nowy kod',host.new_code),('Włącz mysz i klawiaturę',host.desktop.portal.start),
                         ('Udostępnij port w sieci lokalnej',self.firewall),('Otwórz folder odbioru',self.open_folder),
                         ('Zmień folder odbioru na PC',lambda:self.choose_folder('receive')),
                         ('Zmień folder plików dla telefonu',lambda:self.choose_folder('offer')),
                         ('Skonfiguruj Wake-on-LAN',self.configure_wake),
                         ('Odczytaj modele pamięci RAM',self.refresh_ram),
                         ('Odłącz zapamiętany telefon',self.revoke)]:
            button=QPushButton(label);button.clicked.connect(lambda checked=False,fn=cb:fn());layout.addWidget(button)
        self.firewall_msg=''
        self.firewall_busy=False
        self.timer=QTimer(self);self.timer.timeout.connect(self.refresh);self.timer.start(900)
        try:
            self.addr=network()[1]
        except Exception:
            self.addr='Brak adresu LAN'
        self.wake_msg=''
        self.wake_busy=False
        self.wake_timer=QTimer(self);self.wake_timer.timeout.connect(self.refresh_wake);self.wake_timer.start(30000)
        self.refresh_wake()
        self.refresh()

    def choose_folder(self,kind):
        new=QFileDialog.getExistingDirectory(self,'Wybierz folder',str(self.host.folder(kind)))
        if new:
            try:
                self.host.set_folder(kind,new)
            except (OSError,ValueError) as error:
                QMessageBox.warning(self,'Folder',str(error))
        self.refresh()

    def refresh_wake(self):
        def read():
            try:
                target=wake_target()
                self.host.wake=target[2] if target else {}
            except (OSError,ValueError,subprocess.SubprocessError):
                self.host.wake={}
        threading.Thread(target=read,daemon=True).start()

    def configure_wake(self):
        if self.wake_busy:
            return
        try:
            target=wake_target()
        except (OSError,ValueError,subprocess.SubprocessError):
            target=None
        if not target:
            QMessageBox.information(self,'Wake-on-LAN','Podłącz komputer kablem Ethernet.');return
        ident,dev,_=target
        if QMessageBox.question(self,'Wake-on-LAN',f'Włączyć wybudzanie pakietem magicznym dla {dev}? WoL musi też być włączone w BIOS/UEFI.')!=QMessageBox.Yes:
            return
        self.wake_busy=True
        def configure():
            try:
                subprocess.run(['pkexec','/usr/bin/nmcli','connection','modify',ident,'802-3-ethernet.wake-on-lan','magic'],check=True,timeout=120)
                self.wake_msg='Zapisano WoL. Ustawienie zadziała po ponownym połączeniu Ethernet lub restarcie PC.'
            except (OSError,subprocess.SubprocessError):
                self.wake_msg='Nie udało się zmienić ustawienia Wake-on-LAN.'
            finally:
                self.wake_busy=False
        threading.Thread(target=configure,daemon=True).start()

    def refresh_ram(self):
        if getattr(self,'ram_busy',False):
            return
        self.ram_busy=True
        def collect():
            try:
                raw=subprocess.check_output(['pkexec','/usr/sbin/dmidecode','--type','17'],text=True,timeout=120)
                rows=parse_ram(raw)
                if rows:
                    store(self.host.desktop.ram_file,json.dumps(rows))
                self.ram_message='Zapisano modele modułów RAM.' if rows else 'BIOS nie podaje numerów części pamięci.'
            except (OSError,subprocess.SubprocessError):
                self.ram_message='Nie przyznano dostępu do odczytu pamięci RAM.'
            finally:
                self.ram_busy=False
        threading.Thread(target=collect,daemon=True).start()

    def open_folder(self):
        subprocess.Popen(['xdg-open',str(self.host.folder('receive'))],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)

    def revoke(self):
        if QMessageBox.question(self,'Odłącz telefon','Usunąć dostęp zapamiętanego telefonu?')==QMessageBox.Yes:
            self.host.forget()
            self.host.new_code()
            self.refresh()

    def firewall(self):
        if self.firewall_busy:
            return
        try:
            dev,ip,subnet=network()
        except Exception as e:
            QMessageBox.information(self,'Sieć',str(e));return
        if QMessageBox.question(self,'Zapora Fedory',f'Zezwolić urządzeniom z sieci {subnet} na port {PORT} TCP i UDP na interfejsie {dev}?')!=QMessageBox.Yes:
            return
        self.firewall_busy=True
        def configure():
            try:
                zone=subprocess.run(['firewall-cmd','--get-zone-of-interface',dev],capture_output=True,text=True).stdout.strip()
                if not zone or zone=='no zone':
                    zone=subprocess.check_output(['firewall-cmd','--get-default-zone'],text=True).strip()
                rules=[f'--add-rich-rule=rule family="ipv4" source address="{subnet}" port port="{PORT}" protocol="{proto}" accept' for proto in ('tcp','udp')]
                for permanent in ([],['--permanent']):
                    subprocess.run(['pkexec','/usr/bin/firewall-cmd',*permanent,'--zone='+zone,*rules],check=True,timeout=150)
                self.firewall_msg='Port otwarty dla '+subnet
            except Exception:
                self.firewall_msg='Nie udało się ustawić zapory. Sprawdź firewalld i zgodę administratora.'
            finally:
                self.firewall_busy=False
        threading.Thread(target=configure,daemon=True).start()

    def refresh(self):
        if self.marker.exists():
            self.marker.unlink(missing_ok=True)
            self.showNormal();self.raise_();self.activateWindow()
        h=self.host
        phone=h.phone.get('name')
        self.status.setTextFormat(Qt.PlainText)
        self.status.setText(('Połączony' if time.monotonic()-h.last_seen<15 and h.last_seen else 'Zapamiętany')+' telefon · '+phone if phone else 'Oczekiwanie na pierwsze parowanie')
        code=h.code if time.monotonic()<h.expires else ''
        self.code.setText(' '.join(code[i:i+4] for i in range(0,len(code),4)) if code else 'Kod ukryty')
        self.details.setText(f'{self.addr}  ·  '+('Wpisz kod w telefonie. Ważny przez '+str(max(1,int((h.expires-time.monotonic()+59)//60)))+' min.' if code else 'Po sparowaniu telefon wraca automatycznie.')+
                             ('\n'+self.firewall_msg if self.firewall_msg else ''))
        self.input_status.setText(h.desktop.portal.state+('\n'+self.ram_message if getattr(self,'ram_message','') else ''))
        self.folder_status.setText(f"Odbiór: {h.folder('receive')}\nDla telefonu: {h.folder('offer')}"+
                                   ('\n'+self.wake_msg if self.wake_msg else ''))

    def closeEvent(self,event):
        if QSystemTrayIcon.isSystemTrayAvailable():
            self.hide();event.ignore()
        else:
            QApplication.quit()


def main():
    os.umask(0o077)
    app=QApplication(sys.argv)
    app.setApplicationName('RemotePC')
    app.setDesktopFileName('pl.remotepc.Host')
    app.setStyle('Fusion')
    app.setStyleSheet('QWidget{background:#18181b;color:#f5f2ee} QPushButton{background:#302e31;padding:8px;border:1px solid #474246;border-radius:8px} QPushButton:hover{border-color:#ff9862}')
    state=Path(os.environ.get('XDG_STATE_HOME',str(Path.home()/'.local/state')))/'remotepc'
    state.mkdir(parents=True,mode=0o700,exist_ok=True)
    guard=(state/'instance.lock').open('a')
    marker=state/'show-window'
    try:
        fcntl.flock(guard,fcntl.LOCK_EX|fcntl.LOCK_NB)
    except BlockingIOError:
        marker.touch();return
    desktop=Desktop(state)
    shared=Path(QStandardPaths.writableLocation(QStandardPaths.DownloadLocation) or str(Path.home()/'Downloads'))/'RemotePC'
    try:
        host=Host(state,shared,desktop)
        servers=serve(host)
    except Exception as e:
        QMessageBox.critical(None,'RemotePC',str(e));return
    signal.signal(signal.SIGTERM,lambda *_:app.quit())
    signal_timer=QTimer(app);signal_timer.timeout.connect(lambda:None);signal_timer.start(300)
    if not host.phone:
        host.new_code()
    window=Window(host,marker)
    icon=QIcon(str(Path(__file__).with_name('icon.svg')))
    app.setWindowIcon(icon)
    tray=QSystemTrayIcon(icon,app);tray.setToolTip('RemotePC · serwer w sieci lokalnej')
    menu=QMenu()
    menu.addAction('Pokaż RemotePC',window.showNormal)
    menu.addAction('Zakończ RemotePC',app.quit)
    tray.setContextMenu(menu);tray.activated.connect(lambda why: window.showNormal() if why==QSystemTrayIcon.Trigger else None);tray.show()
    if '--autostart' not in sys.argv or not host.phone or not tray.isSystemTrayAvailable():
        window.show()
    if desktop.portal.path.exists():
        desktop.portal.start()
    app.exec()
    for server in servers:
        server.shutdown();server.server_close()

if __name__=='__main__':
    main()
