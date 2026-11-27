"""First-boot/redeploy acceptance against the real binary; synthetic data only."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
PASSWORD = 'synthetic-first-boot-test-password'
PUBLIC_URL = 'https://nromod-production.up.railway.app'

def main(binary):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    base = f'http://127.0.0.1:{port}'
    (ROOT/'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='bootstrap-smoke-', dir=ROOT/'target') as directory:
        data = Path(directory)/'data'
        key = data/'vault.key'
        vault = data/'dashboard.vault'
        env = dict(os.environ, PORT=str(port), NRO_PUBLIC_URL=PUBLIC_URL, NRO_ALLOWED_ORIGINS='',
                   NRO_DATA_DIR=str(data), NRO_KEY_FILE=str(key), NRO_ADMIN_USERNAME='first.owner',
                   NRO_ADMIN_PASSWORD=PASSWORD)
        env.pop('NRO_BIND', None)  # Railway PORT must select 0.0.0.0:$PORT.
        def request(path, method='GET', body=None, token=None, csrf=None):
            headers = {'Origin': PUBLIC_URL}
            if body is not None: headers['Content-Type']='application/json'
            if token: headers['Authorization']='Bearer '+token
            if csrf: headers['X-CSRF-Token']=csrf
            req=urllib.request.Request(base+path, method=method, headers=headers,
                    data=None if body is None else json.dumps(body).encode())
            try: response=urllib.request.urlopen(req,timeout=3)
            except urllib.error.HTTPError as error: response=error
            with response:
                raw=response.read()
                try: result=json.loads(raw)
                except ValueError: result=raw.decode()
                return response.status,response.headers,result
        def stopped(process):
            process.terminate()
            try: logs=process.communicate(timeout=5)[0]
            except subprocess.TimeoutExpired:
                process.kill(); logs=process.communicate(timeout=5)[0]
            assert PASSWORD not in logs, 'Bootstrap secret appeared in startup logs'
            return logs
        def start(environment):
            process=subprocess.Popen([binary],env=environment,stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,encoding='utf-8',
                    creationflags=subprocess.CREATE_NO_WINDOW if os.name=='nt' else 0)
            for _ in range(200):
                if process.poll() is not None:
                    process.communicate(timeout=5)
                    raise AssertionError('Bootstrap backend exited before becoming ready')
                try:
                    if request('/healthz')[0]==200: return process
                except OSError: pass
                time.sleep(.05)
            stopped(process)
            raise AssertionError('Bootstrap backend did not become ready')
        def login(password=PASSWORD):
            status,headers,body=request('/api/login','POST',{'username':'first.owner','password':password,'bearer':True})
            return status,body
        def fingerprint(path): return hashlib.sha256(path.read_bytes()).digest()

        # Bad/missing first-boot settings must be actionable and leave no partial storage.
        for password in (None, 'short'):
            invalid=dict(env)
            if password is None: invalid.pop('NRO_ADMIN_PASSWORD')
            else: invalid['NRO_ADMIN_PASSWORD']=password
            result=subprocess.run([binary],env=invalid,stdin=subprocess.DEVNULL,capture_output=True,
                                  text=True,encoding='utf-8',timeout=15)
            assert result.returncode!=0
            assert PASSWORD not in result.stdout+result.stderr
            assert not key.exists() and not vault.exists()
            if password is None: assert 'NRO_ADMIN_PASSWORD' in result.stderr
        process=start(env)
        try:
            assert request('/')[0]==200
            assert subprocess.run([binary,'healthcheck'],env=env,timeout=5).returncode==0
            status,identity=login(); assert status==200
            token,csrf=identity['token'],identity['csrf']
            account=dict(id='bootstrap_fixture',server='PROJ1',username='synthetic-game-user',
                         password='synthetic-game-password',preset='default_farm',auto_connect=False)
            assert request('/api/accounts','POST',account,token,csrf)[0]==200
            status, headers, bundle = request('/api/accounts/export', 'POST', {'ids': []}, token, csrf)
            assert status == 200 and 'no-store' in headers['Cache-Control']
            assert bundle['accounts'][0]['password'] == 'synthetic-game-password'
            bundle['presets']['default_farm']['settings']['reconnect_wait_minutes'] = 9
            config = bundle['presets']['default_farm']['settings']
            config['auto_discard']['enabled'] = True
            config['auto_discard']['item_ids'] = [1436, 100]
            config['auto_gop']['coupon_refill_enabled'] = True
            config['auto_gop']['coupon_target'] = 123000
            serialized = json.dumps(bundle)
            # Bulk backups can exceed the default 1 MiB API body limit.
            padded = ' ' * (1024 * 1024) + serialized
            status, _, preview = request('/api/accounts/import', 'POST', {'json': padded, 'preview': True}, token, csrf)
            assert status == 200 and preview['report']['updated'] == 1
            assert request('/api/accounts/import', 'POST', {'json': serialized}, token, csrf)[0] == 200
            preset = bundle['presets']['default_farm']
            preset['settings']['reconnect_wait_minutes'] = 11
            assert request('/api/presets/default_farm', 'PUT', preset, token, csrf)[0] == 200
            assert key.is_file() and vault.is_file()
        finally: logs=stopped(process)
        assert 'bootstrap: key created' in logs and 'bootstrap: admin created' in logs
        assert f'listening: 0.0.0.0:{port}' in logs
        key_before,vault_before=fingerprint(key),fingerprint(vault)

        # Invalid credentials and an absent password are BOTH ignored after initialization.
        for password in ('short', None):
            restart=dict(env,NRO_ADMIN_USERNAME='invalid owner name')
            if password is None: restart.pop('NRO_ADMIN_PASSWORD')
            else: restart['NRO_ADMIN_PASSWORD']=password
            process=start(restart)
            try:
                status,identity=login(); assert status==200
                assert login('synthetic-wrong-password')[0]==401
                boot=request('/api/bootstrap',token=identity['token'])[2]
                assert boot['accounts'][0]['id']=='bootstrap_fixture'
                assert boot['presets']['presets']['default_farm']['settings']['reconnect_wait_minutes'] == 11
                config = boot['presets']['presets']['default_farm']['settings']
                assert config['auto_discard']['item_ids'] == [1436, 100]
                assert config['auto_discard']['enabled'] is True
                assert config['auto_gop']['coupon_refill_enabled'] is True
                assert config['auto_gop']['coupon_target'] == 123000
                assert fingerprint(key)==key_before and fingerprint(vault)==vault_before
            finally: logs=stopped(process)
            assert 'bootstrap: key loaded' in logs
            assert 'bootstrap: skipped (already initialized)' in logs
            assert 'bootstrap: admin created' not in logs

        # Existing encrypted data without its original key must never be reset from env.
        key.unlink()  # Only this disposable test fixture.
        result=subprocess.run([binary],env=env,stdin=subprocess.DEVNULL,capture_output=True,
                              text=True,encoding='utf-8',timeout=15)
        assert result.returncode!=0 and not key.exists() and fingerprint(vault)==vault_before
        assert PASSWORD not in result.stdout+result.stderr
        print('Bootstrap smoke PASS: empty single volume, env admin login, Railway PORT, healthcheck, secret-free logs, JSON import/export and preset overwrite, restart preserves key/admin/accounts/presets, invalid/missing env skipped after setup, lost-key vault protected.')

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--binary',default=str(ROOT/'target/release'/('nro-web.exe' if os.name=='nt' else 'nro-web')))
    main(str(Path(parser.parse_args().binary).resolve()))
