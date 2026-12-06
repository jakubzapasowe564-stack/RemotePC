"""Regression tests for the paginated service inventory command."""
import os
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch

import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'desktop'))
from server_agent import Server


FAKE_SYSTEMCTL = """#!/usr/bin/env python3
import os
import sys
args = sys.argv[1:]
user = '--user' in args
if user and os.environ.get('REMOTEPC_TEST_USER_DOWN') == '1':
    sys.exit(1)
if 'list-units' in args:
    print('shared.service loaded active running Shared' if user else
          'shared.service loaded failed failed Shared')
elif 'list-unit-files' in args:
    print('shared.service enabled enabled')
    if not user:
        print('disabled.service disabled enabled')
        print('worker@.service disabled enabled')
        print('worker@one.service disabled enabled')
        for i in range(90):
            print(f'fixture-{i:03}.service disabled disabled')
elif 'show' in args:
    print('Id=allowed.service\\nNames=allowed.service\\nLoadState=loaded\\n'
          'ActiveState=inactive\\nSubState=dead')
else:
    sys.exit(77)
"""


class Services(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        helper = root / 'systemctl'
        helper.write_text(FAKE_SYSTEMCTL)
        helper.chmod(0o700)
        env = patch.dict(os.environ, {'PATH': str(root) + os.pathsep + os.environ['PATH']})
        env.start()
        self.addCleanup(env.stop)
        self.server = Server(root, root, {'services': [
            {'unit': 'allowed.service', 'scope': 'system', 'control': True}]})

    def test_inventory_permissions_and_pagination(self):
        page = self.server.command('serverServices', {})
        self.assertEqual(page['warnings'], [])
        self.assertTrue(page['more'])
        self.assertEqual(len(page['services']), 80)
        self.assertGreater(page['total'], 90)
        next_page = self.server.command('serverServices', {'page': 1})
        self.assertFalse(next_page['more'])
        rows = {(v['scope'], v['unit']): v for v in page['services'] + next_page['services']}
        self.assertEqual(len(rows), page['total'])
        self.assertEqual(rows['system', 'shared.service']['status'], 'failed')
        self.assertEqual(rows['user', 'shared.service']['status'], 'active')
        allowed = rows['system', 'allowed.service']
        self.assertTrue(allowed['logs'] and allowed['control'])
        installed = rows['system', 'disabled.service']
        self.assertEqual(installed['status'], 'unknown')
        self.assertFalse(installed['logs'] or installed['control'])
        self.assertNotIn(('system', 'worker@.service'), rows)
        self.assertIn(('system', 'worker@one.service'), rows)
        for op in ('serverLogs', 'serverControl'):
            with self.assertRaises(PermissionError):
                self.server.command(op, {'unit': 'disabled.service', 'scope': 'system',
                                         'action': 'start'})

    def test_user_failure_preserves_system_inventory(self):
        with patch.dict(os.environ, {'REMOTEPC_TEST_USER_DOWN': '1'}):
            page = self.server.command('serverServices', {})
        self.assertEqual(page['warnings'], ['user'])
        self.assertIn('disabled.service', {row['unit'] for row in page['services']})

    def test_system_and_user_reads_overlap(self):
        # A serial implementation never reaches this barrier on both sides.
        barrier = threading.Barrier(2, timeout=1)
        orig = self.server.run
        def synchronised(args, timeout=5):
            if 'list-units' in args:
                self.assertEqual(timeout, 1.5)
                barrier.wait()
            return orig(args, timeout)
        with patch.object(self.server, 'run', side_effect=synchronised):
            self.assertEqual(self.server.command('serverServices', {})['warnings'], [])

    def test_paired_tls_client_reconnects_and_reads_services(self):
        import hashlib
        import secrets
        import socket
        import ssl
        from backend import Host, frame, header, serve

        root = self.server.shared
        token = secrets.token_hex(32)
        state, shared = root / 'state', root / 'shared'
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE  # The test checks the existing protocol's pin.
        pin = None
        for first_run in (True, False):
            host = Host(state, shared, self.server, role='server')
            tcp, udp = serve(host, '127.0.0.1', 0)
            try:
                if first_run:
                    pin = host.pin
                else:
                    self.assertEqual(pin, host.pin)
                with socket.create_connection(tcp.server_address, timeout=7) as raw:
                    with context.wrap_socket(raw) as tls:
                        self.assertEqual(hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest(), pin)
                        with tls.makefile('rb') as inp, tls.makefile('wb') as out:
                            if first_run:
                                frame(out, {'op': 'pair', 'role': 'server', 'token': token,
                                            'code': host.new_code()})
                                self.assertTrue(header(inp)['ok'])
                            frame(out, {'op': 'serverServices', 'token': token, 'page': 0})
                            reply = header(inp)
                            self.assertTrue(reply['ok'])
                            self.assertIn('disabled.service', {row['unit'] for row in reply['services']})
            finally:
                for service in (tcp, udp):
                    service.shutdown()
                    service.server_close()

    def test_timing_out_user_manager_returns_other_scope(self):
        import subprocess
        import time
        orig = self.server.run
        def timed(args, timeout=5):
            time.sleep(timeout)
            if '--user' in args:
                raise subprocess.TimeoutExpired(args, timeout)
            return orig(args, timeout)
        # Three delayed reads per scope should complete in about 4.5s, not 9s.
        self.server.services.append(('another.service', 'user', False))
        start = time.monotonic()
        with patch.object(self.server, 'run', side_effect=timed):
            page = self.server.command('serverServices', {})
        elapsed = time.monotonic() - start
        print(f'\nService response with simulated timeouts: {elapsed:.2f}s')
        self.assertLess(elapsed, 6)
        self.assertEqual(page['warnings'], ['user'])
        self.assertIn('disabled.service', {row['unit'] for row in page['services']})


if __name__ == '__main__':
    unittest.main()
