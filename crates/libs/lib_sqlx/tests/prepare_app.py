"""Regenerate app SQLx metadata from its migrations, without a developer database.

Run: python crates/libs/lib_sqlx/tests/prepare_app.py
Uses cached Cargo dependencies; compile databases stay in ignored build artifacts.
Run serially with other SQLx fixture workflows.
"""
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile

root = Path(__file__).resolve().parents[4]
app = root / 'crates/apps/app'
artifacts = app / 'target/sqlx-prepare'
artifacts.mkdir(parents=True, exist_ok=True)
# Unique directories avoid locked database handles retained by rustc on Windows.
work = Path(tempfile.mkdtemp(prefix='schema-', dir=artifacts))
database = work / 'compile.sqlite'
connection = sqlite3.connect(database)
try:
    for migration in sorted((app / 'migrations').glob('*.sql')):
        connection.executescript(migration.read_text(encoding='utf-8'))
finally:
    connection.close()
metadata = work / '.sqlx'
metadata.mkdir()
env = os.environ.copy()
env.update(DATABASE_URL='sqlite://' + database.as_posix(), SQLX_OFFLINE='false',
           SQLX_OFFLINE_DIR=str(metadata), VOXY_SQLX_PREPARE='1')
# Force the app's query macros to run even when its source is otherwise fresh.
build_script = app / 'build.rs'
build_script.touch()
result = subprocess.call(['cargo', 'check', '--offline', '-p', 'app'], cwd=root, env=env)
if result == 0:
    destination = app / '.sqlx'
    destination.mkdir(exist_ok=True)
    files = list(metadata.glob('query-*.json'))
    if not files:
        raise SystemExit('No metadata generated; existing metadata left untouched')
    for old in destination.glob('query-*.json'):
        old.unlink()
    for source in files:
        (destination / source.name).write_bytes(source.read_bytes())
    print(f'Generated {len(files)} checked queries in {destination}')
raise SystemExit(result)
