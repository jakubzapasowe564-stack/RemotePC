"""Exercise the native server with a real legacy pairing and the Android wire format."""

import contextlib
import hashlib
import hmac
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
import unittest

PROJECT = Path(__file__).resolve().parents[3]
NATIVE = Path(sys.argv.pop(1)).resolve()
NONCE = "0123456789abcdef0123456789abcdef"
TOKEN = "91" * 32
OTHER_TOKEN = "82" * 32


def send(stream, request):
    data = json.dumps(request).encode()
    stream.write(struct.pack("!I", len(data)) + data)
    stream.flush()


def reply(stream):
    prefix = stream.read(4)
    if len(prefix) != 4:
        raise EOFError("Brakuje ramki odpowiedzi.")
    size, = struct.unpack("!I", prefix)
    return json.loads(stream.read(size))


class Compatibility(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.state = self.directory / "state" / "remotepc-server"
        self.files = self.directory / "files"
        self.files.mkdir()
        (self.files / "visible.txt").write_bytes(b"RemotePC\n")
        (self.files / "inaccessible.txt").symlink_to("/etc/hosts")
        self.config = self.directory / "remotepc-server.json"
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            listener.bind(("127.0.0.1", 0))
            self.port = listener.getsockname()[1]
        tools = self.directory / "commands"
        tools.mkdir()
        self.create_command(tools / "systemctl", """#!/bin/sh
case "$*" in
    *list-units*) printf 'backup.service loaded active running Kopia zapasowa\n' ;;
    *'restart -- backup.service') printf '%s\n' "$*" > "$REMOTEPC_TEST_ACTION" ;;
    *) exit 1 ;;
esac
""")
        self.create_command(tools / "journalctl", "#!/bin/sh\nprintf 'Dziennik usługi backup\n'\n")
        self.env = {
            **os.environ,
            "XDG_STATE_HOME": str(self.state.parent),
            "PATH": f"{tools}:{os.environ['PATH']}",
            "REMOTEPC_TEST_ACTION": str(self.directory / "service-action"),
        }
        self.config.write_text(json.dumps({
            "listen": "127.0.0.1", "port": self.port, "files": str(self.files),
            "services": [{"unit": "backup.service", "scope": "user", "control": True}],
        }))

    @staticmethod
    def create_command(path, source):
        path.write_text(source)
        path.chmod(0o700)

    @contextlib.contextmanager
    def run_agent(self, command):
        process = subprocess.Popen(
            [*command, "run", "--config", self.config],
            env=self.env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        completed = False
        try:
            for _ in range(60):
                if process.poll() is not None:
                    self.fail(process.stderr.read().decode())
                if (self.state / "control.sock").is_socket():
                    break
                time.sleep(0.05)
            else:
                self.fail("Agent nie utworzył gniazda kontrolnego.")
            yield process
            completed = True
        finally:
            if process.poll() is None:
                process.terminate()
            try:
                _, errors = process.communicate(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate()
                raise
            if completed:
                self.assertEqual(process.returncode, 0, errors.decode())

    def local(self, command, action):
        return subprocess.check_output([*command, action], env=self.env, text=True).strip()

    def discover(self):
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as discovery:
            discovery.settimeout(3)
            discovery.sendto(f"RPC2 {NONCE}".encode(), ("127.0.0.1", self.port))
            response, _ = discovery.recvfrom(1024)
        wire, nonce, pin, proof = response.decode().split(" ")
        self.assertEqual((wire, nonce), ("RPC2", NONCE))
        return pin, proof

    @contextlib.contextmanager
    def session(self, pin):
        client = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        client.check_hostname = False
        client.verify_mode = ssl.CERT_NONE
        with socket.create_connection(("127.0.0.1", self.port), timeout=5) as conn:
            with client.wrap_socket(conn, server_hostname="RemotePC") as tls:
                self.assertEqual(hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest(), pin)
                with tls.makefile("rwb") as stream:
                    yield stream

    def request(self, stream, op, **fields):
        send(stream, {"op": op, "token": TOKEN, **fields})
        return reply(stream)

    def test_existing_pairing_survives_and_transfers_work(self):
        legacy = [sys.executable, PROJECT / "desktop/server_agent.py"]
        with self.run_agent(legacy):
            code = "".join(self.local(legacy, "pair").split(": ")[1].split())
            pin, proof = self.discover()
            self.assertEqual(proof, hmac.digest(code.encode(), (NONCE + pin).encode(), "sha256").hex())
            with self.session(pin) as stream:
                self.assertTrue(self.request(stream, "pair", role="server", code=code, device="Android")["ok"])

        original_cert = (self.state / "host.crt").read_bytes()
        original_pairing = (self.state / "phone.json").read_bytes()
        with self.run_agent([NATIVE]):
            self.assertEqual(self.discover(), (pin, ""))
            self.assertEqual((self.state / "host.crt").read_bytes(), original_cert)
            self.assertEqual((self.state / "phone.json").read_bytes(), original_pairing)
            with self.session(pin) as stream:
                status = self.request(stream, "status")
                self.assertEqual((status["ok"], status["role"], status["features"]), (True, "server", 8))
                metrics = self.request(stream, "serverMetrics")
                self.assertGreater(metrics["memoryTotal"], 0)
                self.assertEqual(metrics["sshPort"], 22)
                self.assertEqual(len(self.request(stream, "deviceInfo")["normal"]), 5)
                folders = self.request(stream, "serverFolders", path="/")
                self.assertIn("etc", folders["folders"])

                services = self.request(stream, "serverServices")
                self.assertTrue(any(row["unit"] == "backup.service" and row["control"] for row in services["services"]))
                logs = self.request(stream, "serverLogs", unit="backup.service", scope="user")
                self.assertIn("Dziennik usługi backup", logs["logs"])
                self.assertTrue(self.request(stream, "serverControl", unit="backup.service", scope="user", action="restart")["ok"])
                self.assertIn("restart -- backup.service", (self.directory / "service-action").read_text())

                self.assertEqual(self.request(stream, "files")["names"], ["visible.txt"])
                send(stream, {"op": "put", "token": TOKEN, "name": "plik.txt", "size": 6})
                stream.write(b"Remote")
                stream.flush()
                self.assertEqual(reply(stream)["name"], "plik.txt")
                send(stream, {"op": "putStream", "token": TOKEN, "name": "plik.txt"})
                stream.write(b"\0\0\0\x03PC!\0\0\0\0")
                stream.flush()
                self.assertEqual(reply(stream)["name"], "plik (1).txt")
                fetched = self.request(stream, "get", name="plik (1).txt")
                self.assertEqual(stream.read(fetched["size"]), b"PC!")

            with self.session(pin) as stream:
                send(stream, {"op": "put", "token": TOKEN, "name": "przerwany.txt", "size": 20})
                stream.write("część".encode())
                stream.flush()
            for _ in range(30):
                if not list(self.files.glob(".odbior-*")):
                    break
                time.sleep(0.05)
            self.assertFalse((self.files / "przerwany.txt").exists())
            self.assertEqual(list(self.files.glob(".odbior-*")), [])

            for op, fields in [
                ("serverFolders", {"path": "/var/../etc"}),
                ("serverLogs", {"unit": "other.service", "scope": "user"}),
                ("get", {"name": "inaccessible.txt"}),
                ("status", {"token": OTHER_TOKEN}),
            ]:
                with self.session(pin) as stream:
                    self.assertFalse(self.request(stream, op, **fields)["ok"])

            self.assertIn("cofnięty", self.local([NATIVE], "revoke"))
            with self.session(pin) as stream:
                self.assertFalse(self.request(stream, "status")["ok"])

    def test_fresh_rust_identity_and_pairing(self):
        with self.run_agent([NATIVE]):
            code = "".join(self.local([NATIVE], "pair").split(": ")[1].split())
            pin, proof = self.discover()
            self.assertEqual(proof, hmac.digest(code.encode(), (NONCE + pin).encode(), "sha256").hex())
            with self.session(pin) as stream:
                self.assertFalse(self.request(stream, "pair", role="pc", code=code)["ok"])
            with self.session(pin) as stream:
                self.assertTrue(self.request(stream, "pair", role="server", code=code)["ok"])
            self.assertEqual(self.discover(), (pin, ""))
            with self.session(pin) as stream:
                self.assertFalse(self.request(stream, "pair", token=OTHER_TOKEN, role="server", code=code)["ok"])


if __name__ == "__main__":
    unittest.main()
