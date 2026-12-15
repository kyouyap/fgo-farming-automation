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
