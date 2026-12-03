"""Compile checked generated repositories against a disposable local SQLite schema.

No external database, root lockfile updates, or SQLx checking bypasses.
Usage: python tests/run_sqlite.py [test|clippy]
"""
import os
from pathlib import Path
import sqlite3
import subprocess
import sys

root = Path(__file__).resolve().parent.parent
artifacts = root / "target" / "sqlite-tests"
artifacts.mkdir(parents=True, exist_ok=True)
database = artifacts / "compile.sqlite"
if database.exists():
    database.unlink()
with sqlite3.connect(database) as connection:
    connection.executescript((root / "tests/sqlite/schema.sql").read_text())
with sqlite3.connect(database) as connection:
    connection.executescript((root.parents[1] / "apps/app/migrations/20261204000000_message_cache.sql").read_text())
env = os.environ.copy()
env["DATABASE_URL"] = "sqlite://" + database.as_posix()
env["SQLX_OFFLINE"] = "false"
command = ["cargo", sys.argv[1] if len(sys.argv) > 1 else "test", "--locked", "--offline",
           "--manifest-path", str(root / "tests/sqlite/Cargo.toml"),
           "--target-dir", str(artifacts / "target")]
if len(sys.argv) > 1 and sys.argv[1] == "clippy":
    command += ["--all-targets", "--", "-D", "warnings"]
sys.exit(subprocess.call(command, env=env))
