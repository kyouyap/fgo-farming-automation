"""Replay the monitor's Python contract against the installed CLI entry point."""
import hashlib
import json
import os
import re
from pathlib import Path
import sqlite3
import subprocess

import pytest
import yaml

from scripts.monitor import test_status
from scripts.monitor.test_status import repo


@pytest.fixture
def binary():
    path = Path(os.environ.get('FARM_STATUS_BIN', 'target/debug/farm-status')).resolve()
    if not path.is_file():
        pytest.skip('build farm-status or set FARM_STATUS_BIN')
    return path


def run_profile(path):
    text = path.read_bytes()
    settings = yaml.safe_load(text)
    return dict(quest=settings['quest'], apples=settings.get('apples', []),
                target_wins=None if settings['runs'] == 'unlimited' else settings['runs'],
                support_routes=[], yaml_sha256=hashlib.sha256(text).hexdigest())


@pytest.fixture
def default_profile(repo):
    path = repo / 'examples/lancer-vi.yaml'
    with path.open('a') as yaml_file:
        yaml_file.write("""
version: 1
party: テスト編成
runs: unlimited
mirrored: true
ap_cost: 40
support: {}
turns: [{wave: 1, actions: [{np: 1}]}]
""")
    update_run(repo, profile=run_profile(path), digest='a' * 64)


def mock_check():
    return """if [ "$1" = check ]; then
    [ "$3" = --print-digest ] || exit 1
    printf 'check\n' >> .local/checks
    cat .local/digest
    exit
fi
"""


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
    test_status.test_only_sent_animation_shows_as_sent,
    test_status.test_bond_transition_and_level_up,
    test_status.test_verified_manual_use_exhausts_budget_without_negative_remainder,
], ids=lambda contract: contract.__name__.removeprefix('test_'))
def test_snapshot_contract(repo, default_profile, binary, fake_process, monkeypatch, contract):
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
        detail = normalize_age(actual['detail'])
        assert detail == normalize_age(expected['detail'])
        comparison = {key: actual[key] for key in expected if key not in ('modes', 'detail', 'updated')}
        assert comparison == {key: expected[key] for key in comparison}
        assert actual['modes'] == []
        assert actual['canCheckResume'] == (not check(None, None) and bool(expected['modes']))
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
def control(repo, default_profile, binary):
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    (repo / '.local/digest').write_text('a' * 64)
    exe.write_text('#!/bin/sh\n' + mock_check() + 'echo "$@"\n')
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


@pytest.fixture
def profiles(repo, binary):
    import time

    yaml = '''version: 1
quest: 三波テスト
party: テスト編成
runs: 2
support: {}
apples: [{type: gold, limit: 4}, {type: blue, limit: 6}]
turns: [{wave: 1, actions: [{np: 1}]}]
'''
    profile = repo / '新しい 周回.yaml'
    profile.write_text(yaml)
    other = repo / '別の周回.yaml'
    other.write_text(yaml.replace('三波テスト', '別クエスト'))
    digest = 'a' * 64
    local = repo / '.local'
    digest_file = local / 'digest'
    digest_file.write_text(digest)
    launches = local / 'mock-launches'
    mock = repo / 'target/debug/fgo'
    mock.parent.mkdir(parents=True)
    mock.write_text('#!/bin/sh\n' + mock_check() + """printf '%s\\n' "$@" >> .local/mock-launches
""")
    mock.chmod(0o700)

    def invoke(*arguments, selected=profile, run=None, ok=True):
        cmd = [binary, '--root', repo, '--profile', selected]
        if run:
            cmd.extend(['--run', run])
        result = subprocess.run([*cmd, *arguments], capture_output=True, text=True, timeout=5)
        if ok:
            assert result.returncode == 0, result.stderr
            return json.loads(result.stdout) if result.stdout else None
        assert result.returncode != 0
        assert result.stdout == ''
        return result.stderr

    def add_run(id, path=profile, **updates):
        state = dict(id=id, path=str(path.resolve()), digest=digest, finished=False,
                     profile=run_profile(path), wins=2, departure=2, reason='表示確認が必要',
                     usage={'counts': {'gold': 1, 'blue': 8}})
        state.update(updates)
        with sqlite3.connect(local / 'runs.sqlite3') as db:
            db.execute('INSERT INTO runs VALUES(?)', (json.dumps(state),))
            db.execute('INSERT INTO events(id,event) VALUES(?,?)', (id, 'Stop("表示確認が必要")'))

    def read_launch():
        for _ in range(100):
            if launches.exists():
                return launches.read_text().splitlines()
            time.sleep(.01)
        pytest.fail('runner was not launched')

    return invoke, add_run, profile, other, digest_file, launches, read_launch


def test_select_profile_and_history_with_separate_budgets(repo, profiles):
    invoke, add_run, profile, other, *_ = profiles
    update_run(repo, finished=True)
    add_run('older', finished=True, wins=7, usage={'counts': {'gold': 4}})
    add_run('current')
    add_run('other', path=other, finished=True, wins=9)
    ledger = repo / '.local/runs.sqlite3'
    before = ledger.read_bytes()

    current = invoke(selected=profile.name)
    assert current['profile'] == str(profile)
    assert current['quest'] == '三波テスト'
    assert current['runId'] == 'current' and current['wins'] == 2
    assert current['detail'] == '表示確認が必要'
    assert current['modes'] == [] and current['canCheckResume']
    assert invoke('resume-options')['modes'] == ['support']
    assert current['budgets'] == [
        {'kind': 'gold', 'left': 3, 'limit': 4},
        {'kind': 'blue', 'left': 0, 'limit': 6},
    ]
    assert [run['id'] for run in current['runs']] == ['current', 'older']

    older = invoke(run='older')
    assert older['state'] == '終了' and older['modes'] == [] and older['wins'] == 7
    assert [budget['left'] for budget in older['budgets']] == [0, 6]
    assert invoke(selected=other)['wins'] == 9
    invoke(run='other', ok=False)
    invoke('control', 'other', '0', 'support', ok=False)
    assert ledger.read_bytes() == before


def test_yaml_edits_keep_original_budget_and_identity(repo, profiles):
    invoke, add_run, profile, *_ = profiles
    update_run(repo, finished=True)
    add_run('old', finished=True)
    add_run('current')
    ledger = repo / '.local/runs.sqlite3'
    original = ledger.read_bytes()

    for edited in [profile.read_text().replace('三波テスト', '別クエスト').replace('limit: 4', 'limit: 40'),
                   'quest: 設定不足', None]:
        if edited is None:
            profile.unlink()
        else:
            profile.write_text(edited)
        status = invoke()
        assert status['quest'] == '三波テスト'
        assert status['budgets'][0] == {'kind': 'gold', 'left': 3, 'limit': 4}
        assert not status['canCheckResume'] and status['modes'] == []
        assert invoke('resume-options')['modes'] == []
        assert invoke(run='old')['state'] == '終了'
        assert invoke(run='old')['budgets'] == status['budgets']

    assert not (repo / '.local/checks').exists()
    assert original == ledger.read_bytes()


def test_legacy_budgets_stay_unknown(repo, profiles):
    invoke, add_run, *_ = profiles
    update_run(repo, finished=True)
    add_run('legacy', profile=None)
    status = invoke()
    assert status['quest'] == 'クエスト名不明'
    assert status.get('budgets') is None and status['limits'] is None and status['left'] is None
    assert status['canCheckResume'] and invoke('resume-options')['modes'] == ['support']
    assert invoke('resume-options').get('budgets') is None


@pytest.mark.parametrize('extra,active,modes', [
    ('', False, ['support']),
    ('', True, []),
    ('mirrored: true\nap_cost: 40', True, []),
    ('mirrored: true\nap_cost: 40\nconfirm_departure: true', True, ['battle', 'results']),
    ('mirrored: true\nap_cost: 40\nconfirm_departure: true', False, ['results']),
    ('mirrored: true\nap_cost: 40\nruns: unlimited', True, ['battle', 'results']),
    ('mirrored: true\nap_cost: 40\nruns: unlimited', False, ['support', 'repeat', 'results', 'refill']),
])
def test_resume_options_require_runner_compatible_profile(repo, profiles, extra, active, modes):
    invoke, add_run, path, *_ = profiles
    update_run(repo, finished=True)
    text = path.read_text()
    if 'runs: unlimited' in extra:
        text = text.replace('runs: 2\n', '')
    path.write_text(text + extra)
    add_run('current', active=active, departure=3 if active else 2)
    assert invoke('resume-options')['modes'] == modes


def test_explicit_resume_uses_selected_digest_and_budget(repo, profiles):
    invoke, add_run, profile, _, digest_file, launches, read_launch = profiles
    update_run(repo, finished=True)
    add_run('old', finished=True)
    add_run('live-budget')
    ledger = repo / '.local/runs.sqlite3'
    before = ledger.read_bytes()
    invoke('control', 'old', '0', 'support', run='old', ok=False)
    invoke('control', 'live-budget', '17', 'support', ok=False)
    invoke('control', 'live-budget', '0', 'refill', ok=False)
    digest = digest_file.read_text()
    digest_file.write_text('b' * 64)
    checks = repo / '.local/checks'
    before_checks = checks.read_text()
    assert invoke()['modes'] == [] and invoke()['canCheckResume']
    assert checks.read_text() == before_checks
    stale = invoke('resume-options')
    assert stale['modes'] == [] and not stale['canCheckResume']
    assert stale['state'] == '設定を確認'
    invoke('control', 'live-budget', '0', 'support', ok=False)
    assert not launches.exists()
    digest_file.write_text(digest)
    assert invoke('resume-options')['modes'] == ['support']
    invoke('control', 'live-budget', '0', 'support', run='live-budget')
    assert read_launch() == ['resume', 'live-budget']
    invoke('control', 'live-budget', '0', 'support', ok=False)
    assert ledger.read_bytes() == before


def test_confirmed_first_run_requires_preflight_and_no_history(repo, profiles):
    invoke, add_run, profile, other, digest_file, launches, read_launch = profiles
    assert invoke()['canStart'] is False  # Another profile has an unfinished run.
    invoke('preflight', ok=False)
    update_run(repo, finished=True)
    add_run('closed', path=other, finished=True)
    assert invoke(selected=other)['canStart'] is False
    invoke('preflight', selected=other, ok=False)
    assert invoke()['canStart'] is True
    checked = invoke('preflight')
    digest = checked['digest']
    assert checked['quest'] == '三波テスト' and checked['target_wins'] == 2
    assert [budget['left'] for budget in checked['budgets']] == [4, 6]
    invoke('control', '', '0', 'start', ok=False)
    digest_file.write_text('c' * 64)
    invoke('control', '', '0', 'start', '--digest', digest, ok=False)
    assert not launches.exists()
    digest_file.write_text(digest)
    ledger = repo / '.local/runs.sqlite3'
    before = ledger.read_bytes()
    invoke('control', '', '0', 'start', '--digest', digest)
    invoke('control', '', '0', 'start', '--digest', digest, ok=False)
    assert read_launch() == ['run', str(profile), '--expected-digest', digest]
    assert ledger.read_bytes() == before
    add_run('started', finished=True)
    assert invoke()['canStart'] is False
    invoke('preflight', ok=False)


def test_uninitialized_or_invalid_profile_does_not_create_ledger(repo, profiles):
    invoke, _, profile, *_ = profiles
    ledger = repo / '.local/runs.sqlite3'
    ledger.unlink()
    assert invoke()['state'] == '開始可能'
    assert not ledger.exists()
    profile.write_text('quest: 不十分\n')
    assert invoke()['state'] == '設定を確認'
    assert not invoke()['canStart']
    invoke('preflight', ok=False)
    assert not ledger.exists()


def test_explicit_stop_checks_profile_run_and_process(repo, profiles):
    import signal

    invoke, add_run, profile, other, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('stoppable')
    invoke('control', 'stoppable', '0', 'support')
    read_launch()
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    log_file = pid_file.with_suffix('.log')
    (repo / 'resume').write_text('read -r stop\n')
    with subprocess.Popen(['fgo', 'resume', 'stoppable'], executable='/bin/sh',
                          cwd=repo, stdin=subprocess.PIPE) as runner:
        pid_file.write_text(str(runner.pid))
        with log_file.open('a') as log:
            log.write('stoppable / 2周 / Wave None / Scroll / 使用・予約 {}\n')
        assert invoke()['state'] == '実行中'
        assert '一覧を下へ' in invoke()['detail']
        invoke('control', 'stoppable', str(runner.pid), 'stop', selected=other, ok=False)
        invoke('control', 'different', str(runner.pid), 'stop', ok=False)
        invoke('control', 'stoppable', '0', 'stop', ok=False)
        assert runner.poll() is None
        profile.write_text('quest: 不十分\n')
        assert invoke()['state'] == '実行中'
        invoke('control', 'stoppable', str(runner.pid), 'stop')
        assert runner.wait(timeout=3) in (-signal.SIGINT, 128 + signal.SIGINT)


def test_starting_process_can_stop_before_creating_run_id(repo, profiles):
    import fcntl
    import signal

    invoke, _, profile, _, digest_file, _, read_launch = profiles
    (repo / '.local/runs.sqlite3').unlink()
    digest = digest_file.read_text()
    with (repo / '.local/run.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        assert invoke()['state'] == '実行を確認'
        assert not invoke()['canStart']
        invoke('control', '', '0', 'start', '--digest', digest, ok=False)

    invoke('control', '', '0', 'start', '--digest', invoke('preflight')['digest'])
    read_launch()
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    (repo / 'run').write_text('read -r stop\n')
    with subprocess.Popen(['fgo', 'run', str(profile), '--expected-digest', digest],
                          executable='/bin/sh', cwd=repo, stdin=subprocess.PIPE) as runner:
        pid_file.write_text(str(runner.pid))
        snapshot = invoke()
        assert snapshot['runId'] == '' and snapshot['state'] == '実行中'
        assert snapshot['pid'] == runner.pid and not snapshot['canStart']
        invoke('control', '', str(runner.pid), 'stop')
        assert runner.wait(timeout=3) in (-signal.SIGINT, 128 + signal.SIGINT)
    assert not (repo / '.local/runs.sqlite3').exists()
