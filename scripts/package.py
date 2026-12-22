"""Create deployable source/static archives from an explicit allowlist; never walk runtime data."""
from pathlib import Path
from datetime import datetime
import argparse
import hashlib
import json
import zipfile

ROOT = Path(__file__).resolve().parent.parent
TREES = ('backend', 'crates', 'frontend', 'scripts', 'deploy', 'tests')
FILES = ('Cargo.toml', 'Cargo.lock', 'Dockerfile', 'compose.yaml', 'compose.production.yaml',
         '.gitignore', '.gitattributes', '.dockerignore', 'start_web.cmd', 'README.md')
STATIC = ('index.html', 'app.mjs', 'model.mjs', 'styles.css', 'schema.json', 'config.js')

def inputs():
    found = [ROOT / name for name in FILES]
    for directory in TREES:
        found.extend(p for p in (ROOT / directory).rglob('*') if p.is_file())
    for path in found:
        relative = path.relative_to(ROOT)
        if path.is_symlink() or any(x.lower() in ('data', 'secrets', 'target', 'node_modules', '__pycache__') for x in relative.parts):
            raise ValueError(f'Unexpected runtime entry in source tree: {relative}')
        if any(x.lower().startswith('.env') or 'credentials' in x.lower() for x in relative.parts):
            raise ValueError(f'Private configuration must not be packaged: {relative}')
        if not path.is_file():
            raise ValueError(f'Missing deployment input: {relative}')
    return sorted(set(found))

def verify():
    files = inputs()
    manifests = [ROOT / 'Cargo.toml', *(ROOT / 'backend').glob('Cargo.toml'), *(ROOT / 'crates').glob('*/Cargo.toml')]
    for manifest in manifests:
        if 'NroRustClient' in manifest.read_text(encoding='utf-8'):
            raise ValueError('Source package depends on desktop folder')
    assert 'cargo test --locked --workspace && cargo build' in (ROOT/'Dockerfile').read_text()
    image = (ROOT/'Dockerfile').read_text()
    assert 'NRO_KEY_FILE=/app/data/vault.key' in image
    assert 'ENV NRO_BIND=' not in image and 'ENV PORT=8080' in image
    assert 'NRO_KEY_FILE: /app/secrets/vault.key' in (ROOT/'compose.yaml').read_text()
    schema = json.loads((ROOT/'frontend/schema.json').read_text(encoding='utf-8'))
    expected_sections = {'general', 'auto_mua_nhieu', 'auto_dung_nhanh', 'auto_gop', 'npc_menu_helper', 'auto_rong_than'}
    assert len(schema) == len(expected_sections)
    assert {s['key'] for s in schema} == expected_sections
    assert all((ROOT/'frontend'/p).is_file() for p in STATIC)
    print(f'Deployment verification PASS: {len(files)} source files, standalone paths, 5 Auto schemas, no runtime directories.')
    return files

def write_zip(path, files, prefix=''):
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as archive:
        for file in files:
            archive.write(file, prefix + file.relative_to(ROOT).as_posix())
    return hashlib.sha256(path.read_bytes()).hexdigest()

if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    files = verify()
    if not args.check:
        out = ROOT/'artifacts'
        out.mkdir(exist_ok=True)
        source = out/'NroWeb-source.zip'
        digest = write_zip(source, files, 'NroWeb/')
        with zipfile.ZipFile(out/'NroWeb-frontend.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
            for name in STATIC:
                archive.write(ROOT/'frontend'/name, name)
        exe = ROOT/'target/release/nro-web.exe'
        if exe.is_file():
            with zipfile.ZipFile(out/'NroWeb-windows.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
                archive.write(exe, 'target/release/nro-web.exe')
                for name in ('start_web.cmd', 'scripts/run_local.ps1', 'scripts/setup_dashboard.ps1', 'README.md'):
                    archive.write(ROOT/name, name)
        report = {'created':datetime.now().astimezone().isoformat(), 'source_sha256':digest, 'source_files':len(files), 'contains_runtime_data':False}
        (out/'manifest.json').write_text(json.dumps(report, indent=2),encoding='utf-8')
        print('Created source snapshot, static frontend and Windows package in artifacts/.')
