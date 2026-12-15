"""Replay the monitor's Python contract against the installed CLI entry point."""
import json
import os
import re
from pathlib import Path
import sqlite3
import subprocess

import pytest

from scripts.monitor import test_status
from scripts.monitor.test_status import repo


@pytest.fixture
def binary():
    path = Path(os.environ.get('FARM_STATUS_BIN', 'target/debug/farm-status')).resolve()
    if not path.is_file():
        pytest.skip('build farm-status or set FARM_STATUS_BIN')
    return path


@pytest.fixture
def fake_process(tmp_path):
    # Keep a harmless process with the same argv that the launcher gives fgo.
    (tmp_path / 'resume').write_text('read -r stop\n')
    with subprocess.Popen(['fgo', 'resume', 'test'], executable='/bin/sh',
                          cwd=tmp_path, stdin=subprocess.PIPE) as process:
        yield process.pid
        process.stdin.close()


@pytest.mark.parametrize('contract', [
    test_status.test_mission_control_wait_and_resume,
    test_status.test_dead_pid_keeps_history_and_budget,
    test_status.test_live_ignores_old_stop_and_stale_log_warns,
    test_status.test_equivalent_japanese_path,
    test_status.test_new_launcher_start_is_above_previous_stop,
    test_status.test_animation_tap_only_updates_the_corresponding_skill,
    test_status.test_unresolved_battle_never_offers_refill_or_support,
    test_status.test_only_sent_animation_shows_as_sent,
    test_status.test_bond_transition_and_level_up,
    test_status.test_verified_manual_use_exhausts_budget_without_negative_remainder,
], ids=lambda contract: contract.__name__.removeprefix('test_'))
def test_snapshot_contract(repo, binary, fake_process, monkeypatch, contract):
    reference = test_status.snapshot

    def snapshot(root, check):
        pid_file = root / '.local/verify2/vi.pid'
        stat = pid_file.stat()
        pid_file.write_text(str(fake_process if check(None, None) else 0))
        os.utime(pid_file, ns=(stat.st_atime_ns, stat.st_mtime_ns))
        ledger = root / '.local/runs.sqlite3'
        before = ledger.read_bytes()

        expected = reference(root, check)
        actual = json.loads(subprocess.check_output([binary, '--root', root], text=True))

        assert ledger.read_bytes() == before
        assert re.fullmatch(r'\d\d:\d\d:\d\d', actual['updated'])
        # Either invocation can cross a second boundary while calculating log age.
        normalize_age = lambda detail: re.sub(r'ログ更新\d+秒前$', 'ログ更新0秒前', detail)
        assert {**actual, 'updated': expected['updated'], 'detail': normalize_age(actual['detail'])} == {
            **expected, 'detail': normalize_age(expected['detail']),
        }
        return actual

    monkeypatch.setattr(test_status, 'snapshot', snapshot)
    contract(repo)


def test_refuses_missing_or_ambiguous_ledger(repo, binary):
    ledger = repo / '.local/runs.sqlite3'
    with sqlite3.connect(ledger) as db:
        db.execute('INSERT INTO runs SELECT state FROM runs')
    command = [binary, '--root', repo]
    result = subprocess.run(command, capture_output=True)
    assert result.returncode != 0
    assert not result.stdout

    ledger.unlink()
    result = subprocess.run(command, capture_output=True)
    assert result.returncode != 0
    assert not ledger.exists()


@pytest.fixture
def control(repo, binary):
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    exe.write_text('#!/bin/sh\necho "$@"\n')
    exe.chmod(0o700)
    (repo / '.local/verify2/vi.pid').write_text('0')

    def request(mode, run='test', pid=0):
        return subprocess.run([binary, '--root', repo, 'control', run, str(pid), mode],
                              capture_output=True, text=True, timeout=5)

    return request


def update_run(repo, **fields):
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        state = json.loads(db.execute('SELECT state FROM runs').fetchone()[0])
        state.update(fields)
        db.execute('UPDATE runs SET state=?', (json.dumps(state),))


@pytest.mark.parametrize('mode,flag', [
    ('support', ''), ('repeat', ' --repeat-support'), ('battle', ' --turn-one'),
    ('results', ' --results'), ('refill', ' --repeat-refill'),
])
def test_only_resume_existing_budget(repo, control, mode, flag):
    import time
    update_run(repo, active=mode == 'battle')
    ledger = repo / '.local/runs.sqlite3'
    before = ledger.read_bytes()
    result = control(mode)
    assert not result.returncode, result.stderr
    assert control(mode).returncode  # Same stale snapshot submitted twice.
    log = repo / '.local/verify2/vi.log'
    for _ in range(100):
        if log.read_text():
            break
        time.sleep(.01)
    assert log.read_text().strip() == 'resume test' + flag
    assert before == ledger.read_bytes()


def test_control_rechecks_locks_history_and_display(repo, control):
    import fcntl
    for lock in ('verify2/vi.launch', 'run.lock'):
        with (repo / '.local' / lock).open('a') as file:
            fcntl.flock(file, fcntl.LOCK_EX)
            assert control('support').returncode
    assert control('repeat', run='wrong').returncode
    assert control('support', pid=42).returncode
    assert control('stop').returncode
    assert control('battle').returncode
    assert control('start').returncode
    update_run(repo, active=True)
    assert control('repeat').returncode
    for key in ('pending', 'selection'):
        update_run(repo, active=False, usage={'counts': {}, key: 'bronze'})
        assert control('refill').returncode
    update_run(repo, finished=True, usage={'counts': {}})
    assert control('support').returncode
    assert not (repo / '.local/verify2/vi.log').exists()


def test_control_stop_only_current_mock(repo, control, tmp_path):
    import signal
    (tmp_path / 'resume').write_text('read -r stop\n')
    with subprocess.Popen(['fgo', 'resume', 'test'], executable='/bin/sh',
                          cwd=tmp_path, stdin=subprocess.PIPE) as mock:
        (repo / '.local/verify2/vi.pid').write_text(str(mock.pid))
        assert control('stop', pid=0).returncode
        assert control('support', pid=mock.pid).returncode
        assert mock.poll() is None
        result = control('stop', pid=mock.pid)
        assert not result.returncode, result.stderr
        assert mock.wait(timeout=3) in (-signal.SIGINT, 128 + signal.SIGINT)
