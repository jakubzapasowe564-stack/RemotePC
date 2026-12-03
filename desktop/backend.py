"""Private LAN pairing and length-prefixed JSON over pinned TLS. File bodies follow their headers."""
import errno
import hashlib
import hmac
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import socket
import socketserver
import ssl
import stat
import struct
import subprocess
import tempfile
import threading
import time

PORT = 47441
LIMIT = 5_000_000_000
BLOCK = 65536
HEADER = 128 * 1024
ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789'
LOCAL = [ipaddress.ip_network(n) for n in ('10.0.0.0/8','172.16.0.0/12','192.168.0.0/16','169.254.0.0/16','127.0.0.0/8','100.64.0.0/10')]


def permitted(addr):
    try:
        address=ipaddress.IPv4Address(addr)
    except ipaddress.AddressValueError:
        return False
    return any(address in net for net in LOCAL)


def digest(value):
    return hashlib.sha256(value.encode('utf-8')).hexdigest()


def store(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(data.encode())
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, path)


def frame(stream, data):
    raw = json.dumps(data, ensure_ascii=False).encode()
    if len(raw) > HEADER:
        raise ValueError('Odpowiedź jest za długa.')
    stream.write(struct.pack('!I', len(raw)) + raw)
    stream.flush()


def header(stream):
    prefix = stream.read(4)
    if len(prefix) != 4:
        raise EOFError
    size, = struct.unpack('!I', prefix)
    if not 0 < size <= HEADER:
        raise ValueError('Nieprawidłowy nagłówek.')
    data = json.loads(stream.read(size))
    if not isinstance(data, dict):
        raise ValueError('Nieprawidłowe żądanie.')
    return data


def filename(name):
    if (not isinstance(name, str) or not name or name.startswith('.') or len(name.encode()) > 220
            or any(ord(c) < 32 or c in '/\\' for c in name)):
        raise ValueError('Nieprawidłowa nazwa pliku.')
    return name


def copy_stream(src, dest):
    total = 0
    while True:
        raw = src.read(4)
        if len(raw) != 4:
            raise EOFError
        size, = struct.unpack('!I', raw)
        if not size:
            return
        total += size
        if size > BLOCK or total > LIMIT:
            raise ValueError('Limit transferu to 5 GB.')
        copy_exact(src, dest, size)


def copy_exact(src, dest, length):
    while length:
        chunk = src.read(min(length, 65536))
        if not chunk:
            raise EOFError
        dest.write(chunk)
        length -= len(chunk)


def publish_file(temp,target):
    try:
        os.link(temp,target)
        return
    except OSError as error:
        if error.errno not in (errno.EOPNOTSUPP,errno.ENOSYS,errno.EPERM,errno.EMLINK):
            raise
    # Some removable filesystems cannot hard-link. Reserve the destination atomically.
    fd=os.open(target,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    os.close(fd)
    try:
        os.replace(temp,target)
    except OSError:
        target.unlink(missing_ok=True)
        raise


class Host:
    def __init__(self, path, shared, desktop, *, role="pc"):
        self.path, self.shared, self.desktop = path, shared, desktop
        self.role = role
        path.mkdir(mode=0o700, parents=True, exist_ok=True)
        shared.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.lock = threading.RLock()
        self.folder_path = path/'folders.json'
        self.folders = json.loads(self.folder_path.read_text()) if self.folder_path.exists() else {}
        self.wake = {}
        self.token_path = path/'phone.json'
        self.phone = json.loads(self.token_path.read_text()) if self.token_path.exists() else {}
        self.code, self.expires, self.last_seen = '', 0, 0
        self.name = socket.gethostname()[:64]
        cert, key = path/'host.crt', path/'host.key'
        if not cert.exists() or not key.exists():
            if self.phone:
                raise RuntimeError('Brak certyfikatu zapamiętanego komputera.')
            subprocess.run(['openssl','req','-x509','-newkey','ec','-pkeyopt','ec_paramgen_curve:prime256v1',
                            '-nodes','-days','3650','-subj','/CN=RemotePC','-keyout',str(key),'-out',str(cert)],
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            key.chmod(0o600)
        self.pin = hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text())).hexdigest()
        self.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.tls.minimum_version = ssl.TLSVersion.TLSv1_2
        self.tls.load_cert_chain(cert, key)

    def folder(self, kind):
        with self.lock:
            return Path(self.folders.get(kind, self.shared))

    def set_folder(self, kind, value):
        folder = Path(value).resolve(strict=True)
        if not folder.is_dir() or folder == self.path or self.path in folder.parents:
            raise ValueError('Wybierz zwykły folder plików.')
        with self.lock:
            updated = {**self.folders, kind: str(folder)}
            store(self.folder_path, json.dumps(updated))
            self.folders = updated

    def new_code(self):
        with self.lock:
            self.code = ''.join(secrets.choice(ALPHABET) for _ in range(16))
            self.expires = time.monotonic() + 600
            return self.code

    def forget(self):
        with self.lock:
            store(self.token_path, '{}')
            self.phone = {}
            self.code = ''
            self.last_seen = 0

    def discovery(self, packet):
        try:
            prefix, nonce = packet.decode('ascii').split(' ')
        except (UnicodeError, ValueError):
            return None
        if prefix != 'RPC2' or not re.fullmatch('[a-f0-9]{32}', nonce):
            return None
        with self.lock:
            proof = ''
            if self.code and time.monotonic() < self.expires:
                proof = hmac.new(self.code.encode(), (nonce+self.pin).encode(), 'sha256').hexdigest()
        return ('RPC2 '+nonce+' '+self.pin+' '+proof).encode()

    def authorize(self, req):
        token = req.get('token','')
        if not isinstance(token,str) or not re.fullmatch('[0-9a-f]{64}',token):
            raise PermissionError
        with self.lock:
            if req.get('op') == 'pair':
                # The handset precommits its own credential. A lost reply can be recovered with status.
                known = self.phone.get('hash','')
                if not hmac.compare_digest(known,digest(token)):
                    if not self.code or time.monotonic() >= self.expires or not hmac.compare_digest(str(req.get('code','')),self.code):
                        raise PermissionError
                    phone = dict(hash=digest(token),name=str(req.get('device','Android'))[:64])
                    store(self.token_path,json.dumps(phone))
                    self.phone = phone
                    self.code = ''
            if not hmac.compare_digest(self.phone.get('hash',''),digest(token)):
                raise PermissionError
            self.last_seen = time.monotonic()

    def request(self, req, inp, out):
        op = req.get('op')
        if op == 'pair' and req.get('role', self.role) != self.role:
            raise ValueError('Odpowiedziało urządzenie innego typu. Sprawdź adres i port.')
        self.authorize(req)
        if op in ('pair','status'):
            frame(out,dict(ok=True,name=self.name,features=8 if self.role=='server' else 7,
                           limit=LIMIT,wake=self.wake,role=self.role))
        elif op == 'files':
            names = []
            for f in self.folder('offer').iterdir():
                try:
                    filename(f.name)
                    info = f.lstat()
                    if stat.S_ISREG(info.st_mode) and info.st_size <= LIMIT:
                        names.append(f.name)
                except (ValueError, OSError):
                    continue
            frame(out,dict(ok=True,names=sorted(names,key=str.casefold)[:250],folder=self.folder('offer').name))
        elif op == 'get':
            name=filename(req.get('name'))
            fd=os.open(self.folder('offer')/name,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
            with os.fdopen(fd,'rb') as f:
                st=os.fstat(f.fileno())
                if not stat.S_ISREG(st.st_mode) or st.st_size>LIMIT:
                    raise ValueError('Plik przekracza limit 5 GB lub jest niedostępny.')
                frame(out,dict(ok=True,name=name,size=st.st_size))
                copy_exact(f,out,st.st_size)
                out.flush()
        elif op in ('put', 'putStream'):
            name=filename(req.get('name'))
            size=req.get('size')
            if op=='put' and (type(size) is not int or not 0<=size<=LIMIT):
                raise ValueError('Limit transferu to 5 GB.')
            folder = self.folder('receive')
            temp = None
            try:
                with tempfile.NamedTemporaryFile(dir=folder,prefix='.odbior-',delete=False) as f:
                    temp = Path(f.name)
                    if op=='putStream':
                        copy_stream(inp,f)
                    else:
                        copy_exact(inp,f,size)
                    f.flush()
                    os.fsync(f.fileno())
                for n in range(1000):
                    target=folder/(name if n==0 else f'{Path(name).stem} ({n}){Path(name).suffix}')
                    try:
                        publish_file(temp,target)
                        break
                    except FileExistsError:
                        continue
                else:
                    raise ValueError('Za dużo plików o tej nazwie.')
            finally:
                if temp is not None:
                    temp.unlink(missing_ok=True)
            frame(out,dict(ok=True,name=target.name))
        else:
            frame(out,dict(ok=True,**self.desktop.command(op,req)))


class TCP(socketserver.ThreadingMixIn,socketserver.TCPServer):
    allow_reuse_address=True
    daemon_threads=True
    slots=threading.BoundedSemaphore(20)
    def verify_request(self,request,address):
        return permitted(address[0]) and self.slots.acquire(False)
    def process_request_thread(self,request,address):
        try:
            super().process_request_thread(request,address)
        finally:
            self.slots.release()


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(8)
        try:
            with self.server.host.tls.wrap_socket(self.request,server_side=True) as conn:
                conn.settimeout(25)
                with conn.makefile('rb') as inp,conn.makefile('wb') as out:
                    while True:
                        try:
                            self.server.host.request(header(inp),inp,out)
                        except PermissionError as error:
                            frame(out,dict(ok=False,error=str(error)[:180] or 'Brak zgody na połączenie. Sprawdź parowanie.'))
                            return
                        except (ValueError,RuntimeError,OSError,subprocess.SubprocessError) as e:
                            frame(out,dict(ok=False,error=str(e)[:180] or 'Polecenie odrzucone.'))
                            return
        except (EOFError,OSError,UnicodeError):
            return


class Discovery(socketserver.BaseRequestHandler):
    def handle(self):
        packet,sock=self.request
        if permitted(self.client_address[0]):
            reply=self.server.host.discovery(packet)
            if reply:
                sock.sendto(reply,self.client_address)


def serve(host, addr='0.0.0.0', port=PORT):
    tcp=TCP((addr,port),Handler)
    try:
        udp=socketserver.UDPServer((addr,tcp.server_address[1]),Discovery)
    except OSError:
        tcp.server_close()
        raise
    for server in (tcp,udp):
        server.host=host
        threading.Thread(target=server.serve_forever,daemon=True).start()
    return tcp,udp
