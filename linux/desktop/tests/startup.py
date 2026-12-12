"""Check that the desktop window and RPC listener start with state from the Python app."""

import hashlib
import json
import os
from pathlib import Path
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import time

PORT = 47441
TOKEN = "56" * 32


def request(connection, op):
    data = json.dumps({"op": op, "token": TOKEN}).encode()
    connection.write(struct.pack("!I", len(data)) + data)
    connection.flush()
    length, = struct.unpack("!I", connection.read(4))
    return json.loads(connection.read(length))


def wait_for_port(process):
    for _ in range(100):
        if process.poll() is not None:
            raise RuntimeError(process.stderr.read().decode())
        try:
            return socket.create_connection(("127.0.0.1", PORT), timeout=0.1)
        except OSError:
            time.sleep(0.05)
    raise RuntimeError("Program PC nie otworzył portu.")


with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    home, state, offer, receive = (root / name for name in ("home", "state/remotepc", "offer", "receive"))
    for folder in (home, state, offer, receive):
        folder.mkdir(parents=True)
    (offer / "zapisany-folder.txt").write_text("RemotePC\n")
    (state / "phone.json").write_text(json.dumps({
        "name": "Android", "hash": hashlib.sha256(TOKEN.encode()).hexdigest(),
    }))
    (state / "folders.json").write_text(json.dumps({"offer": str(offer), "receive": str(receive)}))
    cert, key = state / "host.crt", state / "host.key"
    subprocess.run(
        ["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
         "-nodes", "-days", "1", "-subj", "/CN=RemotePC", "-keyout", key, "-out", cert],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=True,
    )
    pem = cert.read_text()
    expected_pin = hashlib.sha256(ssl.PEM_cert_to_DER_cert(pem)).hexdigest()
    desktop = subprocess.Popen(
        [sys.argv[1]], env={**os.environ, "HOME": str(home), "XDG_STATE_HOME": str(state.parent),
                            "SLINT_BACKEND": "winit-software"},
        stderr=subprocess.PIPE,
    )
    completed = False
    try:
        # The listener starts before the window, so keep the process alive long enough to show it.
        with wait_for_port(desktop) as socket_fd:
            socket_fd.settimeout(7)
            time.sleep(0.65)
            if desktop.poll() is not None:
                raise RuntimeError(desktop.stderr.read().decode())
            client = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            client.check_hostname = False
            client.verify_mode = ssl.CERT_NONE
            with client.wrap_socket(socket_fd, server_hostname="RemotePC") as tls:
                assert hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest() == expected_pin
                with tls.makefile("rwb") as stream:
                    status = request(stream, "status")
                    assert status["ok"] and status["role"] == "pc" and status["features"] == 7
                    assert request(stream, "files")["names"] == ["zapisany-folder.txt"]
                    assert len(request(stream, "deviceInfo")["normal"]) == 5
        completed = True
    finally:
        if desktop.poll() is None:
            desktop.terminate()
        try:
            _, errors = desktop.communicate(timeout=6)
        except subprocess.TimeoutExpired:
            desktop.kill()
            desktop.communicate()
            raise
        if completed and desktop.returncode != 0:
            raise RuntimeError(errors.decode())
