"""Exercise the real executable with disposable synthetic data and two allowed origins."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.request
import urllib.error

ROOT = Path(__file__).resolve().parent.parent
PASSWORD = 'synthetic-release-test-password'

def main(binary):
    with socket.socket() as reserve:
        reserve.bind(('127.0.0.1', 0))
        port = reserve.getsockname()[1]
    origin = f'http://127.0.0.1:{port}'
    frontend = 'http://localhost:18081'
    (ROOT/'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='release-test-', dir=ROOT/'target') as directory:
        env = dict(os.environ, NRO_BIND=f'127.0.0.1:{port}', NRO_PUBLIC_URL=origin,
                   NRO_ALLOWED_ORIGINS=frontend, NRO_DATA_DIR=str(Path(directory)/'data'),
                   NRO_KEY_FILE=str(Path(directory)/'secrets/key'))
        setup = subprocess.run([binary, 'setup', '--username', 'admin', '--password-stdin'], input=PASSWORD,
                               text=True, encoding='utf-8', capture_output=True, env=env, timeout=20)
        assert setup.returncode == 0, 'CLI setup failed'
        again = subprocess.run([binary, 'setup', '--password-stdin'], input=PASSWORD,
                               text=True, encoding='utf-8', capture_output=True, env=env, timeout=20)
        assert again.returncode != 0, 'Setup must refuse overwriting existing data'
        def request(path, method='GET', data=None, token=None, csrf=None, source=origin):
            headers = {'Origin': source}
            if token: headers['Authorization'] = f'Bearer {token}'
            if csrf: headers['X-CSRF-Token'] = csrf
            if data is not None: headers['Content-Type'] = 'application/json'
            req = urllib.request.Request(origin+path, method=method, headers=headers,
                    data=None if data is None else json.dumps(data).encode())
            try: response = urllib.request.urlopen(req, timeout=5)
            except urllib.error.HTTPError as error: response = error
            with response:
                raw = response.read()
                try: body = json.loads(raw)
                except (ValueError, UnicodeDecodeError): body = raw.decode()
                return response.status, response.headers, body
        def start():
            process = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                       creationflags=subprocess.CREATE_NO_WINDOW if os.name=='nt' else 0)
            for _ in range(100):
                if process.poll() is not None: raise AssertionError('Backend exited during startup')
                try:
                    if request('/healthz')[0] == 200: return process
                except OSError: pass
                time.sleep(.05)
            process.terminate(); process.wait(timeout=5)
            raise AssertionError('Backend startup timed out')
        def stop(process):
            process.terminate()
            try: process.wait(timeout=5)
            except subprocess.TimeoutExpired: process.kill(); process.wait(timeout=5)
        process = start()
        try:
            assert subprocess.run([binary,'healthcheck'],env=env,timeout=5).returncode==0
            assert request('/api/bootstrap')[0] == 401
            for path in ('/', '/app.mjs', '/model.mjs', '/config.js', '/styles.css', '/schema.json'):
                status, headers, body = request(path)
                assert status == 200, path
                assert headers['X-Content-Type-Options'] == 'nosniff'
            assert 'text/javascript' in request('/app.mjs')[1]['Content-Type']
            status, headers, login = request('/api/login','POST',{'username':'admin','password':PASSWORD},source=origin)
            assert status==200 and login['token'] is None and 'HttpOnly' in headers['Set-Cookie']
            status, headers, login = request('/api/login','POST',{'username':'admin','password':PASSWORD,'bearer':True},source=frontend)
            assert status==200 and headers['Access-Control-Allow-Origin']==frontend
            token, csrf = login['token'], login['csrf']
            def api(path, method='GET', data=None):
                return request('/api/'+path,method,data,token,csrf,frontend)
            account = dict(id='release_fixture',server='PROJ1',username='synthetic-game-user',
                           password='synthetic-game-password',preset='default_farm',auto_connect=False)
            assert api('accounts','POST',account)[0]==200
            boot = api('bootstrap')[2]
            assert boot['accounts'][0]['id']=='release_fixture'
            assert 'synthetic-game-password' not in json.dumps(boot)
            cfg = boot['defaults']; cfg['reconnect_wait_minutes']=8
            assert cfg['auto_mua_nhieu']['destination']=={'map_id':5,'map_name':'Đảo Kamê'}
            cfg['auto_mua_nhieu']['destination']={'map_id':24,'map_name':'Làng Aru'}
            cfg['auto_mua_nhieu']['target_npc_id']=56
            cfg['npc_menu_helper']['destination']={'map_id':7,'map_name':'Làng Mori'}
            assert api('settings','PUT',{'ids':['release_fixture'],'settings':cfg})[0]==200
            assert api('world?account=release_fixture')[2]['detail']['settings']['reconnect_wait_minutes']==8
            assert api('commands','POST',{'ids':['release_fixture'],'action':'retry_travel'})[0]==400
            schema=request('/schema.json')[2]
            mua=next(section for section in schema if section['key']=='auto_mua_nhieu')
            assert any(field['key']=='destination.map_id' for group in mua['groups'] for field in group['fields'])
            assert 'Thử lại Capsule' in request('/app.mjs')[2]
            assert request('/api/settings','PUT',{'ids':['release_fixture'],'settings':cfg},token,'invalid',frontend)[0]==403
            assert request('/api/bootstrap',token=token,source='https://untrusted.example')[0]==403
            stop(process); process = start()
            assert api('bootstrap')[0]==401, 'Restart must invalidate sessions'
            login = request('/api/login','POST',{'username':'admin','password':PASSWORD,'bearer':True},source=frontend)[2]
            token, csrf = login['token'], login['csrf']
            assert api('world?account=release_fixture')[2]['detail']['settings']['reconnect_wait_minutes']==8
            restored=api('world?account=release_fixture')[2]['detail']
            assert restored['settings']['auto_mua_nhieu']['destination']=={'map_id':24,'map_name':'Làng Aru'}
            assert restored['settings']['auto_mua_nhieu']['target_npc_id']==56
            assert restored['settings']['npc_menu_helper']['destination']=={'map_id':7,'map_name':'Làng Mori'}
            assert restored['travel_retry_available'] is False
            assert api('accounts/delete','POST',{'ids':['release_fixture']})[0]==200
            assert api('bootstrap')[2]['accounts']==[]
            print('Release smoke PASS: CLI setup/overwrite guard, custom-port healthcheck, embedded assets, cookie/split-origin login, CORS/CSRF, settings persistence/restart, account deletion.')
        finally: stop(process)

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--binary',default=str(ROOT/'target/release'/('nro-web.exe' if os.name=='nt' else 'nro-web')))
    main(str(Path(parser.parse_args().binary).resolve()))
