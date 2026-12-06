"""RemotePC for Linux servers, usable without a desktop session."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
import os
from pathlib import Path
import pwd
import re
import shutil
import signal
import socket
import socketserver
import subprocess
import threading

from backend import Host, permitted, serve
from hardware import device_info

UNIT = re.compile(r'(?:[A-Za-z0-9_.:@-]|\\x[0-9a-fA-F]{2}){1,160}\.service')
OPERATIONS = frozenset(('start','stop','restart'))
DEFAULT_PORT = 47442
PAGE_SIZE = 80
SYSTEM_ROOTS = frozenset(('boot', 'etc', 'home', 'media', 'mnt', 'opt', 'root', 'srv',
                          'tmp', 'usr', 'var'))


class Server:
    def __init__(self, state, shared, config):
        self.shared = shared
        self.ram_inventory = state/'ram-inventory.json'
        self.private_state = state.resolve()
        self.ssh_port = config.get('ssh_port', 22)
        if type(self.ssh_port) is not int or not 1 <= self.ssh_port <= 65535:
            raise ValueError('Port SSH musi być liczbą z zakresu 1–65535.')
        self.services = []
        for entry in config.get('services', []):
            if not isinstance(entry,dict):
                raise ValueError('Każda usługa wymaga wpisu w formacie obiektu JSON.')
            unit, scope = entry.get('unit',''), entry.get('scope','system')
            if not isinstance(unit,str) or not UNIT.fullmatch(unit) or scope not in ('system','user'):
                raise ValueError('Nieprawidłowa usługa w konfiguracji.')
            self.services.append((unit,scope,entry.get('control') is True))
        if len(self.services)>32 or len({(unit,scope) for unit,scope,_ in self.services})!=len(self.services):
            raise ValueError('Lista usług może zawierać do 32 niepowtarzających się wpisów.')

    def metrics(self):
        memory = {}
        for line in Path('/proc/meminfo').read_text().splitlines():
            key, _, content = line.partition(':')
            if key in ('MemTotal','MemAvailable'):
                memory[key] = int(content.split()[0])*1024
        disks = shutil.disk_usage(self.shared)
        return {'hostname':socket.gethostname(),
                'sshUser':pwd.getpwuid(os.getuid()).pw_name,'sshPort':self.ssh_port,
                'uptime':int(float(Path('/proc/uptime').read_text().split()[0])),
                'load':list(os.getloadavg()),'threads':os.cpu_count() or 0,
                'memoryTotal':memory.get('MemTotal',0),
                'memoryUsed':max(0,memory.get('MemTotal',0)-memory.get('MemAvailable',0)),
                'diskTotal':disks.total,'diskUsed':disks.used}

    def command(self, op, req):
        if op=='deviceInfo':
            return device_info(self.ram_inventory)
        if op=='serverMetrics':
            return self.metrics()
        if op=='serverServices':
            services, warnings = self.list_services()
            return {**self.page(services, req, 'services'), 'warnings':warnings}
        if op=='serverFolders':
            return self.list_folders(req)
        if op not in ('serverLogs','serverControl'):
            raise ValueError('Ta funkcja nie jest dostępna w trybie serwera.')
        unit, scope = req.get('unit'), req.get('scope')
        service = next((entry for entry in self.services if entry[:2]==(unit,scope)),None)
        if service is None:
            raise PermissionError('Usługa nie jest udostępniona na serwerze.')
        if op=='serverLogs':
            return {'logs':self.logs(unit,scope),'unit':unit}
        action=req.get('action')
        if not service[2] or not isinstance(action,str) or action not in OPERATIONS:
            raise PermissionError('Ta akcja nie jest dozwolona dla tej usługi.')
        result=self.run(self.systemctl(scope)+[action,'--',unit],timeout=5)
        if result.returncode:
            raise RuntimeError('systemd odrzucił polecenie. Sprawdź uprawnienia konta na serwerze.')
        return {'unit':unit,'action':action}

    @staticmethod
    def systemctl(scope):
        return ['systemctl','--no-pager','--no-ask-password']+(['--user'] if scope=='user' else [])

    @staticmethod
    def run(args, timeout=5):
        return subprocess.run(args,capture_output=True,text=True,errors='replace',timeout=timeout,
                              env={**os.environ,'LC_ALL':'C'})

    @staticmethod
    def page(rows, req, key):
        page = req.get('page', 0)
        if type(page) is not int or not 0 <= page <= 10000:
            raise ValueError('Nieprawidłowy numer strony.')
        page = min(page, max(0, (len(rows)-1)//PAGE_SIZE))
        start = page * PAGE_SIZE
        return {key:rows[start:start+PAGE_SIZE], 'page':page, 'more':start+PAGE_SIZE<len(rows), 'total':len(rows)}

    def _service_inventory(self, scope):
        entries = [(unit, allowed) for unit, group, allowed in self.services if group == scope]
        prefix = self.systemctl(scope)
        states = {}
        incomplete = False

        def read(*args, accept_partial=False):
            nonlocal incomplete
            try:
                result = self.run(prefix + list(args), timeout=1.5)
            except (OSError, subprocess.TimeoutExpired):
                incomplete = True
                return ''
            if result.returncode:
                incomplete = True
                if not accept_partial:
                    return ''
            return result.stdout

        for line in read('list-units', '--all', '--type=service', '--no-legend',
                         '--plain', '--full').splitlines():
            fields = line.split(maxsplit=4)
            if len(fields) >= 4 and UNIT.fullmatch(fields[0]):
                unit, load, status, substatus = fields[:4]
                states[unit] = (load, status, substatus, False, False)

        missing = {unit for unit, _ in entries if unit not in states}
        if missing:
            raw = read('show', '--property=Id,Names,ActiveState,SubState,LoadState',
                       '--', *sorted(missing), accept_partial=True)
            for block in raw.strip().split('\n\n'):
                props = dict(line.split('=', 1) for line in block.splitlines() if '=' in line)
                for name in set(props.get('Names', '').split()) | {props.get('Id')}:
                    if name in missing:
                        states[name] = (props.get('LoadState', ''), props.get('ActiveState', 'unknown'),
                                        props.get('SubState', ''), False, False)

        for line in read('list-unit-files', '--type=service', '--no-legend', '--full').splitlines():
            fields = line.split()
            if len(fields) >= 2 and UNIT.fullmatch(fields[0]) and not fields[0].endswith('@.service'):
                states.setdefault(fields[0], ('', 'unknown', '', False, False))

        for unit, allowed in entries:
            load, status, substatus, _, _ = states.get(unit, ('', 'unknown', '', False, False))
            states[unit] = (load, status, substatus, True, allowed and load == 'loaded')

        rows = [{'unit': unit, 'scope': scope, 'status': status, 'substatus': substatus,
                 'load': load, 'logs': logs, 'control': control}
                for unit, (load, status, substatus, logs, control) in states.items()]
        return rows, incomplete

    def list_services(self):
        result, warnings = [], []
        scopes = ('system', 'user')
        # Each scope can wait for up to three reads. Run both concurrently
        # rather than adding up to nine seconds to the mobile request.
        with ThreadPoolExecutor(max_workers=len(scopes)) as pool:
            jobs = {scope: pool.submit(self._service_inventory, scope) for scope in scopes}
            for scope in scopes:
                rows, incomplete = jobs[scope].result()
                result.extend(rows)
                if incomplete:
                    warnings.append(scope)
        order = {'failed': 0, 'active': 1}
        result.sort(key=lambda row: (not row['logs'], order.get(row['status'], 2),
                                     row['unit'].casefold(), row['scope']))
        return result, warnings

    def list_folders(self, req):
        path = req.get('path', '/')
        if not isinstance(path,str) or not path.startswith('/') or len(path)>2048 or '\x00' in path:
            raise ValueError('Nieprawidłowa ścieżka katalogu.')
        parts = path[1:].split('/') if path != '/' else []
        if parts and (len(parts)>64 or parts[0] not in SYSTEM_ROOTS
                      or any(not part or part.startswith('.') for part in parts)):
            raise ValueError('Ten katalog jest poza widokiem folderów systemowych.')
        if self.private_state == Path(path) or self.private_state in Path(path).parents:
            raise ValueError('Ten katalog jest poza widokiem folderów systemowych.')
        flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
        try:
            with ExitStack() as stack:
                fd = os.open('/', flags)
                stack.callback(os.close, fd)
                for part in parts:
                    fd = os.open(part, flags, dir_fd=fd)
                    stack.callback(os.close, fd)
                with os.scandir(fd) as entries:
                    folders = [e.name for e in entries if not e.name.startswith('.')
                               and (parts or e.name in SYSTEM_ROOTS) and e.is_dir(follow_symlinks=False)
                               and Path(path)/e.name != self.private_state
                               and not any(0xD800 <= ord(c) <= 0xDFFF for c in e.name)]
        except PermissionError:
            raise ValueError('Konto agenta nie ma dostępu do tego katalogu.') from None
        except (FileNotFoundError, NotADirectoryError):
            raise ValueError('Ten katalog jest niedostępny.') from None
        folders.sort(key=lambda name:(name.casefold(),name))
        return {**self.page(folders,req,'folders'), 'path':path}

    def logs(self,unit,scope):
        args=['journalctl','--no-pager','-n','65','-o','short-iso']
        args+=['--user','--user-unit',unit] if scope=='user' else ['--unit',unit]
        result=self.run(args)
        if result.returncode:
            raise RuntimeError('Konto agenta nie ma dostępu do dziennika tej usługi.')
        return result.stdout[-24000:] or 'Brak wpisów w dzienniku.'


class PairRequest(socketserver.StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(2)
        message=self.rfile.readline(24)
        if message==b'pair\n':
            self.wfile.write((self.server.host.new_code()+'\n').encode())
        elif message==b'revoke\n':
            self.server.host.forget()
            self.wfile.write(b'ok\n')


def local_code(path, action):
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(3)
        conn.connect(str(path))
        conn.sendall((action+'\n').encode())
        reply=conn.makefile('rb').readline(64).decode().strip()
    if action=='pair' and re.fullmatch(r'[A-HJ-NP-Z2-9]{16}',reply):
        print('Kod parowania: '+' '.join(reply[i:i+4] for i in range(0,16,4)))
    elif action=='revoke' and reply=='ok':
        print('Dostęp telefonu cofnięty.')
    else:
        raise RuntimeError('Nieprawidłowa odpowiedź agenta.')


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action',choices=['run','pair','revoke'],nargs='?',default='run')
    parser.add_argument('--config',type=Path, default=Path(os.environ.get('XDG_CONFIG_HOME',Path.home()/'.config'))/'remotepc-server.json')
    args=parser.parse_args()
    os.umask(0o077)
    if os.geteuid()==0:
        parser.error('Uruchom agenta z osobnego zwykłego konta Linux.')
    state=Path(os.environ.get('XDG_STATE_HOME',Path.home()/'.local/state'))/'remotepc-server'
    control=state/'control.sock'
    if args.action!='run':
        try:
            local_code(control,args.action)
        except OSError:
            parser.error('Agent nie działa. Uruchom go przez systemctl --user start remotepc-server.')
        return
    config=json.loads(args.config.read_text()) if args.config.exists() else {}
    shared=Path(config.get('files',str(Path.home()/'RemotePC-Server'))).expanduser().resolve()
    if shared==state.resolve() or state.resolve() in shared.parents or shared in state.resolve().parents:
        parser.error('Folder plików musi być oddzielony od kluczy agenta.')
    address=config.get('listen','0.0.0.0')
    port=config.get('port',DEFAULT_PORT)
    if not isinstance(address,str) or (address not in ('0.0.0.0', '127.0.0.1') and not permitted(address)) or type(port) is not int or not 1024<=port<=65535:
        parser.error('Ustaw prywatny adres IPv4 i port z zakresu 1024–65535.')
    host=Host(state,shared,Server(state,shared,config),role='server')
    tcp,udp=serve(host,address,port)
    control.unlink(missing_ok=True)
    unix=socketserver.UnixStreamServer(str(control),PairRequest)
    unix.host=host
    threading.Thread(target=unix.serve_forever,daemon=True).start()
    stopped=threading.Event()
    signal.signal(signal.SIGTERM,lambda *_:stopped.set())
    signal.signal(signal.SIGINT,lambda *_:stopped.set())
    print(f'RemotePC Server · {address}:{port}',flush=True)
    try:
        notify = os.environ.get('NOTIFY_SOCKET')
        if notify:
            if notify.startswith('@'):
                notify = '\0' + notify[1:]
            with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as sender:
                sender.sendto(b'READY=1', notify)
        stopped.wait()
    finally:
        for server in (tcp,udp,unix):
            server.shutdown()
            server.server_close()
        control.unlink(missing_ok=True)


if __name__=='__main__':
    main()
