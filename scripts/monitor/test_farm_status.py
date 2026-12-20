"""Replay the monitor's Python contract against the installed CLI entry point."""
import hashlib
import json
import os
import re
from pathlib import Path
import sqlite3
import subprocess
import shutil
import time
import unicodedata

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


@pytest.fixture(scope='module')
def native_runner(tmp_path_factory):
    folder = tmp_path_factory.mktemp('monitor-runner')
    source = folder / 'runner.c'
    source.write_text(r"""
#include <stdlib.h>
#include <sys/stat.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    char line[128];
    if (argc == 4 && !strcmp(argv[1], "check") && !strcmp(argv[3], "--print-digest")) {
        FILE *checks = fopen(".local/checks", "a");
        if (!checks) return 1;
        fputs("check\n", checks);
        fclose(checks);
        FILE *digest = fopen(".local/digest", "r");
        if (!digest || !fgets(line, sizeof(line), digest)) return 1;
        fputs(line, stdout);
        return fclose(digest);
    }
    if (getenv("FGO_MONITOR_STOP_FILE") && getchar() != '1') return 2;
    FILE *launch = fopen(".local/mock-launching", "w");
    if (!launch) return 1;
    for (int i = 1; i < argc; ++i) fprintf(launch, "%s\n", argv[i]);
    if (fclose(launch) || rename(".local/mock-launching", ".local/mock-launches")) return 1;
    const char *request = getenv("FGO_MONITOR_STOP_FILE");
    for (int i = 0; i < 500 && !access(".local/hold", F_OK); ++i) {
        FILE *pending = request ? fopen(request, "r") : NULL;
        int signal = pending ? fgetc(pending) : EOF;
        if (pending) fclose(pending);
        if (signal == '1') {
            FILE *stopped = fopen(".local/mock-stopped", "w");
            if (!stopped) return 1;
            fputs("stop requested", stopped);
            return fclose(stopped);
        }
        usleep(10000);
    }
    return 0;
}
""")
    runner = folder / 'runner'
    subprocess.run(['cc', str(source), '-o', str(runner)], check=True)
    return runner


@pytest.fixture
def fake_process(repo, native_runner):
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    shutil.copy(native_runner, exe)
    hold = repo / '.local/hold'
    hold.touch()
    with subprocess.Popen(['fgo', 'resume', 'test'], executable=exe, cwd=repo) as process:
        yield process.pid
        hold.unlink()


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
        assert 'processToken' not in actual
        assert actual['canCheckResume'] == (not check(None, None) and bool(expected['modes']))
        return actual

    monkeypatch.setattr(test_status, 'snapshot', snapshot)
    contract(repo)


def test_refuses_missing_or_ambiguous_ledger(repo, binary):
    ledger = repo / '.local/runs.sqlite3'
    with sqlite3.connect(ledger) as db:
        db.execute("INSERT INTO runs SELECT 'duplicate',state,finished FROM runs")
    command = [binary, '--root', repo]
    result = subprocess.run(command, capture_output=True)
    assert result.returncode != 0
    assert not result.stdout

    ledger.unlink()
    result = subprocess.run(command, capture_output=True)
    assert result.returncode != 0
    assert not ledger.exists()


@pytest.fixture
def control(repo, default_profile, binary, native_runner):
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    (repo / '.local/digest').write_text('a' * 64)
    shutil.copy(native_runner, exe)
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
    launch = repo / '.local/mock-launches'
    for _ in range(100):
        if launch.exists():
            break
        time.sleep(.01)
    assert launch.read_text().splitlines() == ['resume', 'test', *flag.split()]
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


def test_control_refuses_an_unrelated_executable_with_the_same_arguments(repo, control):
    (repo / 'resume').write_text('read -r stop\n')
    with subprocess.Popen(['fgo', 'resume', 'test'], executable='/bin/sh',
                          cwd=repo, stdin=subprocess.PIPE) as mock:
        (repo / '.local/verify2/vi.pid').write_text(str(mock.pid))
        assert control('stop', pid=0).returncode
        try:
            assert mock.poll() is None
            result = control('stop', pid=mock.pid)
            assert result.returncode != 0
            assert mock.poll() is None
        finally:
            mock.stdin.close()


@pytest.fixture
def profiles(repo, binary, native_runner):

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
    shutil.copy(native_runner, mock)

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
            db.execute('INSERT INTO runs VALUES(?,?,?)', (id, json.dumps(state), state['finished']))
            if state['wins']:
                db.execute('INSERT INTO events(id,departure,event) VALUES(?,?,?)',
                           (id, state['wins'], 'Victory'))
            db.execute('INSERT INTO events(id,departure,event) VALUES(?,?,?)',
                       (id, state['departure'], 'Stop("表示確認が必要")'))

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
        {'kind': 'gold', 'left': 3, 'limit': 4, 'confirmed': 1, 'reserved': 0},
        {'kind': 'blue', 'left': 0, 'limit': 6, 'confirmed': 8, 'reserved': 0},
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
        assert status['budgets'][0] == {'kind': 'gold', 'left': 3, 'limit': 4, 'confirmed': 1, 'reserved': 0}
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
    ('mirrored: true\nap_cost: 40\nconfirm_departure: true', False, ['support', 'repeat', 'results']),
    ('mirrored: true\nap_cost: 40\nruns: unlimited\nnatural_ap_wait_secs: 20', False, ['support', 'repeat', 'results', 'refill']),
    ('mirrored: true\nap_cost: 40\nruns: unlimited', True, ['battle', 'results']),
    ('mirrored: true\nap_cost: 40\nruns: unlimited', False, ['support', 'repeat', 'results', 'refill']),
])
def test_resume_options_require_runner_compatible_profile(repo, profiles, extra, active, modes):
    invoke, add_run, path, *_ = profiles
    update_run(repo, finished=True)
    text = path.read_text()
    if 'runs: unlimited' in extra:
        text = text.replace('runs: 2\n', '')
    if 'natural_ap_wait_secs' in extra:
        text = re.sub(r'apples: .*', 'apples: []', text)
    path.write_text(text + extra)
    add_run('current', active=active, departure=3 if active else 2)
    assert invoke('resume-options')['modes'] == modes


def test_auto_casts_do_not_offer_first_turn_resume(repo, profiles):
    invoke, add_run, path, *_ = profiles
    update_run(repo, finished=True)
    text = path.read_text().replace('runs: 2', 'mirrored: true\nap_cost: 40\nruns: unlimited')
    path.write_text(text.replace('wave: 1,', 'wave: 1, auto_casts: {nps: [{np: 2}]},'))
    add_run('current', active=True, departure=3)
    assert invoke('resume-options')['modes'] == ['results']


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


def test_confirmed_start_requires_preflight_and_finished_history(repo, profiles):
    invoke, add_run, profile, other, digest_file, launches, read_launch = profiles
    assert invoke()['canStart'] is False  # Another profile has an unfinished run.
    invoke('preflight', ok=False)
    update_run(repo, finished=True)
    add_run('closed', path=other, finished=True)
    assert invoke(selected=other)['canStart'] is True
    assert invoke('preflight', selected=other)['previous_runs'] == 1
    assert invoke()['canStart'] is True
    checked = invoke('preflight')
    assert checked['previous_runs'] == 0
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

    # The next run must follow the run shown in the approval.
    add_run('aaaa01', finished=True)
    add_run('aaaa02', finished=True)
    assert invoke()['runId'] == 'aaaa02' and invoke()['state'] == '終了'
    assert invoke('preflight')['previous_runs'] == 2
    assert invoke(run='aaaa01')['canStart'] is False
    launches.unlink()
    for stale in ['', 'aaaa01']:
        invoke('control', stale, '0', 'start', '--digest', digest, ok=False)
    assert not launches.exists()
    hold = repo / '.local/hold'
    hold.touch()
    try:
        invoke('control', 'aaaa02', '0', 'start', '--digest', digest)
        assert read_launch() == ['run', str(profile), '--expected-digest', digest,
                                 '--previous-run', 'aaaa02']
        # Before its run exists, the new process is shown instead of the old result.
        starting = invoke()
        assert starting['state'] == '実行中' and starting['runId'] == ''
        assert starting['pid'] > 1 and starting['processToken'] and not starting['canStart']
        assert invoke(run='aaaa02')['runId'] == ''
        invoke('control', 'aaaa02', '0', 'start', '--digest', digest, ok=False)
    finally:
        hold.unlink()


QUEST_MENU_SETTINGS = """mirrored: true
ap_cost: 40
flow:
  quest_menu: {anchor: [100,110,16,12], button: [501,275,16,12], proof: [140,110,16,12]}
"""


@pytest.mark.parametrize(('settings', 'route'), [
    ('', 'support'),
    (QUEST_MENU_SETTINGS, 'quest_menu_or_support'),
    (QUEST_MENU_SETTINGS + 'initial_refill: false\n', 'quest_menu_or_support'),
    (QUEST_MENU_SETTINGS + 'initial_refill: true\n', 'initial_refill'),
])
def test_preflight_reports_configured_start_route(repo, profiles, settings, route):
    invoke, _, profile, _, _, launches, _ = profiles
    update_run(repo, finished=True)
    with profile.open('a') as yaml_file:
        yaml_file.write(settings)
    ledger = repo / '.local/runs.sqlite3'
    original = ledger.read_bytes()
    assert invoke()['canStart']
    checked = invoke('preflight')
    assert checked['start_route'] == route
    assert [(budget['kind'], budget['limit']) for budget in checked['budgets']] == [('gold', 4), ('blue', 6)]
    assert not launches.exists() and ledger.read_bytes() == original


@pytest.mark.parametrize('settings', [
    'initial_refill: true\n',
    QUEST_MENU_SETTINGS + 'initial_refill: "true"\n',
    QUEST_MENU_SETTINGS + 'initial_refill: null\n',
])
def test_invalid_initial_refill_never_launches_or_changes_budgets(repo, profiles, settings):
    invoke, _, profile, _, digest_file, launches, _ = profiles
    update_run(repo, finished=True)
    with profile.open('a') as yaml_file:
        yaml_file.write(settings)
    ledger = repo / '.local/runs.sqlite3'
    original = ledger.read_bytes()
    assert not invoke()['canStart']
    invoke('preflight', ok=False)
    invoke('control', '', '0', 'start', '--digest', digest_file.read_text(), ok=False)
    assert not launches.exists() and ledger.read_bytes() == original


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


@pytest.fixture
def hold_runner(repo):
    hold = repo / '.local/hold'
    hold.touch()
    yield
    hold.unlink()


def assert_stop_received(repo):
    stopped = repo / '.local/mock-stopped'
    for _ in range(100):
        if stopped.exists() and stopped.read_text() == 'stop requested':
            return
        time.sleep(.01)
    pytest.fail('runner did not receive a stop request')


def test_explicit_stop_checks_profile_run_and_process(repo, profiles, hold_runner):
    invoke, add_run, profile, other, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('stoppable')
    invoke('control', 'stoppable', '0', 'support')
    assert read_launch() == ['resume', 'stoppable']
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    with pid_file.with_suffix('.log').open('a') as log:
        log.write('stoppable / 2周 / Wave None / Scroll / 使用・予約 {}\n')
    snapshot = invoke()
    assert snapshot['state'] == '実行中'
    assert '一覧を下へ' in snapshot['detail']
    pid = str(snapshot['pid'])
    token = ['--process-token', snapshot['processToken']]
    invoke('control', 'stoppable', pid, 'stop', *token, selected=other, ok=False)
    invoke('control', 'different', pid, 'stop', *token, ok=False)
    invoke('control', 'stoppable', '0', 'stop', *token, ok=False)
    invoke('control', 'stoppable', pid, 'stop', ok=False)
    invoke('control', 'stoppable', pid, 'stop', '--process-token', 'older-generation', ok=False)
    assert not (repo / '.local/mock-stopped').exists()

    record = pid_file.with_suffix('.process.json')
    original = record.read_text()
    stale = json.loads(original)
    stale['identity']['started'] = 'unknown-start-time'
    record.write_text(json.dumps(stale))
    assert 'processToken' not in invoke()
    invoke('control', 'stoppable', pid, 'stop', *token, ok=False)
    assert not (repo / '.local/mock-stopped').exists()

    record.write_text(original)
    profile.write_text('quest: 不十分\n')
    assert invoke()['state'] == '実行中'
    invoke('control', 'stoppable', pid, 'stop', *token)
    assert_stop_received(repo)


def test_pause_controls_require_the_current_run_pid_token_and_epoch(repo, profiles, hold_runner):
    invoke, add_run, _, other, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('pause-fixture')
    invoke('control', 'pause-fixture', '0', 'support')
    assert read_launch() == ['resume', 'pause-fixture']
    initial = invoke()
    pid, token = str(initial['pid']), initial['processToken']
    assert 'pauseState' not in initial
    invoke('control', 'pause-fixture', pid, 'pause', '--process-token', token,
           '--pause-epoch', '0', ok=False)
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    # The C stand-in registers support, as the real runner does before observing.
    pid_file.with_name(token).write_bytes(b"\0" * 10)
    initial = invoke()
    assert initial['pauseState'] == 'available' and initial['pauseEpoch'] == 0

    def control(mode, epoch, *, process=pid, secret=token, **options):
        return invoke('control', 'pause-fixture', process, mode,
                      '--process-token', secret, '--pause-epoch', str(epoch), **options)

    control('pause', 0, secret='another-launch', ok=False)
    control('pause', 0, process='0', ok=False)
    control('pause', 0, selected=other, ok=False)
    control('pause', 1, ok=False)
    assert invoke()['pauseState'] == 'available'
    control('pause', 0)
    paused = invoke()
    assert paused['state'] == '一時停止' and paused['pauseState'] == 'paused'
    assert paused['pauseEpoch'] == 1 and 'recognition_area' not in paused
    control('continue', 0, ok=False)
    invoke('control', 'pause-fixture', pid, 'continue', '--process-token', token, ok=False)
    assert invoke()['pauseState'] == 'paused'

    invoke('control', 'pause-fixture', pid, 'stop-after-run', '--process-token', token)
    assert invoke()['stopAfterRun'] == 'pending' and invoke()['pauseState'] == 'paused'
    invoke('control', 'pause-fixture', pid, 'stop', '--process-token', token)
    assert_stop_received(repo)


def test_recognition_area_is_fresh_and_bound_to_live_process(repo, profiles, hold_runner):
    invoke, add_run, _, _, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('area-check')
    invoke('control', 'area-check', '0', 'support')
    assert read_launch() == ['resume', 'area-check']
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    log = pid_file.with_suffix('.log')
    with log.open('a') as out:
        out.write('area-check / 2周 / Wave None / Scroll / 使用・予約 {}\n')

    def append_area(data):
        with log.open('a') as out:
            out.write(f'@recognition-area {json.dumps(data, separators=(",", ":"))}\n')

    area = dict(pixels=[650, 330], canvas=[0, 0, 650, 330],
                viewport=[73, 29, 522, 294], cards=[64, 29, 522, 294],
                checks=[dict(role='cards', rect=[527, 279, 84, 36], matched=True),
                        dict(role='support', rect=[438, 29, 157, 36], matched=False)],
                captured_at_ms=time.time_ns() // 1_000_000)
    append_area(area)
    snapshot = invoke()
    assert snapshot['recognition_area'] == area
    assert '一覧を下へ' in snapshot['detail']
    assert '@recognition-area' not in snapshot['detail']

    append_area(None)
    cleared = invoke()
    assert 'recognition_area' not in cleared
    if output := os.environ.get('FGO_SYNTHETIC_AREA_PAIR'):
        with Path(output).open('x', encoding='utf-8') as stream:
            json.dump([snapshot, cleared], stream)
    append_area(dict(area, captured_at_ms=1))
    assert 'recognition_area' not in invoke()

    append_area(dict(area, captured_at_ms=time.time_ns() // 1_000_000))
    assert 'recognition_area' in invoke()
    record = pid_file.with_suffix('.process.json')
    original = record.read_text()
    stale = json.loads(original)
    stale['identity']['started'] = 'unknown-start-time'
    record.write_text(json.dumps(stale))
    assert 'recognition_area' not in invoke()
    record.write_text(original)

    invoke('control', 'area-check', str(snapshot['pid']), 'stop',
           '--process-token', snapshot['processToken'])
    assert_stop_received(repo)


def test_recognition_updates_do_not_refresh_the_age_of_a_completed_input(repo, profiles, hold_runner):
    invoke, add_run, _, _, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('area-age')
    invoke('control', 'area-age', '0', 'support')
    assert read_launch() == ['resume', 'area-age']
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    log = pid_file.with_suffix('.log')
    now = time.time_ns() // 1_000_000
    started = (now - 90_000) * 1_000_000
    os.utime(pid_file, ns=(started, started))
    with log.open('a') as out:
        out.write('area-age / 2周 / Wave None / Scroll / 使用・予約 {}\n')
    assert invoke()['state'] == '実行中'  # Logs without telemetry still use their mtime.

    area = dict(pixels=[650, 330], canvas=[0, 0, 650, 330],
                viewport=[73, 29, 522, 294], captured_at_ms=now)
    with log.open('a') as out:
        out.write(f'@farm-action-ms {now - 65_000}\n')
        out.write(f'@recognition-area {json.dumps(area, separators=(",", ":"))}\n')
    snapshot = invoke()
    assert snapshot['recognition_area'] == area
    assert snapshot['state'] == '応答確認'
    assert '一覧を下へ' in snapshot['detail']

    with log.open('a') as out:
        out.write(f'@farm-action-ms {time.time_ns() // 1_000_000}\n')
        out.write('@recognition-area null\n')
    assert invoke()['state'] == '実行中'
    invoke('control', 'area-age', str(snapshot['pid']), 'stop',
           '--process-token', snapshot['processToken'])
    assert_stop_received(repo)


def test_stop_after_run_is_authenticated_and_immediate_stop_takes_priority(repo, profiles, hold_runner):
    invoke, add_run, profile, other, *_ = profiles
    update_run(repo, finished=True)
    add_run('stoppable')
    invoke('control', 'stoppable', '0', 'support')
    snapshot = invoke()
    assert snapshot['stopAfterRun'] == 'available'
    pid = str(snapshot['pid'])
    token = snapshot['processToken']
    args = ['--process-token', token]
    invoke('control', 'stoppable', pid, 'stop-after-run', *args, selected=other, ok=False)
    invoke('control', 'different', pid, 'stop-after-run', *args, ok=False)
    invoke('control', 'stoppable', '0', 'stop-after-run', *args, ok=False)
    invoke('control', 'stoppable', pid, 'stop-after-run', ok=False)
    invoke('control', 'stoppable', pid, 'stop-after-run', '--process-token',
           'older-generation', ok=False)

    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    request = pid_file.parent / token
    record = pid_file.with_suffix('.process.json')
    original = record.read_text()
    stale = json.loads(original)
    stale['identity']['started'] = 'unknown-start-time'
    record.write_text(json.dumps(stale))
    assert 'stopAfterRun' not in invoke()
    invoke('control', 'stoppable', pid, 'stop-after-run', *args, ok=False)

    legacy = json.loads(original)
    legacy.pop('supports_after_run')
    record.write_text(json.dumps(legacy))
    assert 'stopAfterRun' not in invoke()
    invoke('control', 'stoppable', pid, 'stop-after-run', *args, ok=False)
    record.write_text(original)

    # A file at the old path cannot receive either stop request.
    saved = request.rename(request.with_suffix('.old'))
    request.touch()
    invoke('control', 'stoppable', pid, 'stop-after-run', *args, ok=False)
    assert request.read_bytes() == b''
    saved.replace(request)
    assert request.read_bytes() == b''

    profile.write_text('quest: 不十分\n')
    invoke('control', 'stoppable', pid, 'stop-after-run', *args)
    invoke('control', 'stoppable', pid, 'stop-after-run', *args)
    pending = invoke()
    assert pending['stopAfterRun'] == 'pending'
    assert 'この周回で停止予定' in pending['detail']
    assert pending['processToken'] == token
    assert not (repo / '.local/mock-stopped').exists()

    invoke('control', 'stoppable', pid, 'stop', *args)
    assert_stop_received(repo)
    assert request.read_bytes() == b'1'


def test_explicit_stop_refuses_the_same_runner_in_another_workspace(repo, profiles, binary, tmp_path):
    invoke, add_run, profile, *_ = profiles
    update_run(repo, finished=True)
    add_run('stoppable')

    other_root = tmp_path / 'other-workspace'
    shutil.copytree(repo, other_root, ignore=shutil.ignore_patterns('target'))
    exe_dir = other_root / 'target/debug'
    exe_dir.mkdir(parents=True)
    (exe_dir / 'fgo').symlink_to(repo / 'target/debug/fgo')
    with sqlite3.connect(other_root / '.local/runs.sqlite3') as db:
        rowid, state = db.execute('SELECT rowid, state FROM runs ORDER BY rowid DESC LIMIT 1').fetchone()
        state = {**json.loads(state), 'path': str(other_root / profile.name)}
        db.execute('UPDATE runs SET state=? WHERE rowid=?', (json.dumps(state), rowid))
    hold = other_root / '.local/hold'
    hold.touch()

    def other(*arguments):
        return subprocess.check_output(
            [binary, '--root', other_root, '--profile', profile.name, *arguments],
            text=True, timeout=5,
        )

    try:
        other('control', 'stoppable', '0', 'support')
        snapshot = json.loads(other())
        other_pid, = (other_root / '.local/monitor').glob('*/run.pid')
        identity = unicodedata.normalize('NFC', str(profile.resolve()))
        profile_key = hashlib.sha256(identity.encode()).hexdigest()
        folder = repo / '.local/monitor' / profile_key
        folder.mkdir(parents=True)
        pid, token = str(snapshot['pid']), snapshot['processToken']
        for source in (other_pid, other_pid.with_suffix('.process.json')):
            shutil.copy(source, folder / source.name)
        os.link(other_pid.parent / token, folder / token)
        assert invoke()['state'] == '停止'
        invoke('control', 'stoppable', pid, 'stop', '--process-token', token, ok=False)
        assert not (other_root / '.local/mock-stopped').exists()
        other('control', 'stoppable', pid, 'stop', '--process-token', token)
        assert_stop_received(other_root)
    finally:
        hold.unlink()


@pytest.mark.parametrize("assigned", [True, False])
def test_starting_process_can_stop_before_creating_run_id(repo, profiles, hold_runner, assigned):
    import fcntl

    invoke, _, profile, _, digest_file, _, read_launch = profiles
    ledger = repo / '.local/runs.sqlite3'
    ledger.rename(ledger.with_suffix('.backup'))
    digest = digest_file.read_text()
    with (repo / '.local/run.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        assert invoke()['state'] == '実行を確認'
        assert not invoke()['canStart']
        invoke('control', '', '0', 'start', ok=False)

    invoke('control', '', '0', 'start', '--digest', invoke('preflight')['digest'])
    assert read_launch() == ['run', str(profile), '--expected-digest', digest]
    snapshot = invoke()
    assert snapshot['runId'] == '' and snapshot['state'] == '実行中'
    assert snapshot['pid'] > 1 and not snapshot['canStart']
    invoke('control', '', str(snapshot['pid']), 'stop-after-run',
           '--process-token', snapshot['processToken'])
    assert invoke()['stopAfterRun'] == 'pending'
    if assigned:
        ledger.with_suffix('.backup').rename(ledger)
        update_run(repo, finished=True)
        profiles[1]('started')
        assert invoke()['runId'] == 'started'
        invoke('control', '', str(snapshot['pid']), 'stop', '--process-token', 'x' * 32, ok=False)
    invoke('control', '', str(snapshot['pid']), 'stop', '--process-token', snapshot['processToken'])
    assert_stop_received(repo)
    assert ledger.exists() == assigned

def test_control_does_not_release_a_runner_if_stop_registration_fails(repo, control):
    exe = repo / 'target/debug/fgo'
    exe.write_text('#!/bin/sh\n' + mock_check() + 'read -r start && touch .local/released\n')
    result = control('support')
    assert result.returncode != 0
    assert not (repo / '.local/released').exists()
    assert not (repo / '.local/verify2/vi.process.json').exists()


def test_scheduled_stop_resumes_from_verified_results_with_a_fresh_request(repo, profiles, hold_runner):
    invoke, add_run, _, _, _, _, read_launch = profiles
    update_run(repo, finished=True)
    reason = 'この周回の終了後に停止しました'
    add_run('paused', reason=reason, wins=1, departure=1)
    paused = invoke('resume-options')
    assert paused['detail'] == reason
    assert paused['modes'] == ['results']
    invoke('control', 'paused', '0', 'support', ok=False)
    invoke('control', 'paused', '0', 'results')
    assert read_launch() == ['resume', 'paused', '--results']
    resumed = invoke()
    assert resumed['stopAfterRun'] == 'available'
    invoke('control', 'paused', str(resumed['pid']), 'stop', '--process-token', resumed['processToken'])
    assert_stop_received(repo)


@pytest.mark.parametrize('legacy,configured', [(True, True), (False, False), (False, True)])
def test_first_refill_resume_modes(repo, profiles, legacy, configured):
    invoke, add_run, profile, _, _, launches, read_launch = profiles
    update_run(repo, finished=True)
    text = profile.read_text().replace(
        'runs: 2', 'runs: unlimited\nmirrored: true\nap_cost: 40\nnatural_ap_wait_secs: 20'
    )
    profile.write_text(re.sub(r'apples: .*', 'apples: []', text))
    usage = {'counts': {'bronze': 3}, 'before_ap': 10} if legacy else {'counts': {}}
    add_run('first', wins=0, departure=0, usage=usage,
            repeat_support_pending=configured and not legacy)
    repeat = legacy or configured
    assert invoke('resume-options')['modes'] == (
        ['repeat', 'refill'] if repeat else ['support', 'refill']
    )
    if repeat:
        invoke('control', 'first', '0', 'support', ok=False)
        assert not launches.exists()
    mode = 'repeat' if repeat else 'refill'
    invoke('control', 'first', '0', mode)
    assert read_launch() == ['resume', 'first', '--repeat-support' if repeat else '--repeat-refill']


def test_legacy_latest_victory_after_abort(repo, profiles):
    invoke, add_run, profile, *_ = profiles
    update_run(repo, finished=True)
    profile.write_text(profile.read_text().replace(
        'runs: 2', 'runs: unlimited\nmirrored: true\nap_cost: 40'
    ))
    add_run('legacy-history', wins=1, departure=2, usage={'counts': {'gold': 1}})
    ledger = repo / '.local/runs.sqlite3'
    with sqlite3.connect(ledger) as db:
        db.execute("DELETE FROM events WHERE id='legacy-history'")
        db.executemany("INSERT INTO events(id,departure,event) VALUES('legacy-history',?,?)",
                       [(1, 'Depart'), (1, 'Abort'), (2, 'Depart'), (2, 'Victory')])
    before = ledger.read_bytes()
    assert invoke('resume-options')['modes'] == ['support', 'repeat', 'results', 'refill']
    assert ledger.read_bytes() == before
    with sqlite3.connect(ledger) as db:
        db.execute("UPDATE events SET event='Abort' WHERE id='legacy-history' AND departure=2 AND event='Victory'")
        db.execute("UPDATE events SET event='Victory' WHERE id='legacy-history' AND departure=1 AND event='Abort'")
    assert invoke('resume-options')['modes'] == ['support']


def test_repeat_reservation_abort_retains_repeat_resume_modes(repo, profiles):
    invoke, add_run, profile, *_ = profiles
    update_run(repo, finished=True)
    profile.write_text(profile.read_text().replace(
        'runs: 2', 'runs: unlimited\nmirrored: true\nap_cost: 40'
    ))
    add_run('aborted-first-pick', wins=0, departure=1, repeat_support_pending=True)
    assert invoke('resume-options')['modes'] == ['repeat', 'refill']


def test_unconfirmed_quest_entry_blocks_refill_and_support(repo, profiles):
    invoke, add_run, profile, _, _, launches, _ = profiles
    update_run(repo, finished=True)
    profile.write_text(profile.read_text().replace('runs: 2', 'runs: unlimited\nmirrored: true\nap_cost: 40'))
    add_run('menu', wins=0, departure=0, flow_reserved=['quest_menu', 'quest_open'], usage={'counts': {}})
    assert invoke('resume-options')['modes'] == []
    for mode in ['support', 'refill']:
        invoke('control', 'menu', '0', mode, ok=False)
    assert not launches.exists()


@pytest.mark.parametrize('updates,expected', [
    ({'reason': 'サポートを手動で選択してください'}, True),
    ({'reason': '出撃を中止しました', 'manual_party_pending': True}, True),
    ({'reason': '出撃前に停止しました', 'manual_party_pending': True}, True),
    ({'reason': '手動停止'}, False),
    ({'manual_party_pending': True, 'repeat_support_pending': True}, False),
    ({'manual_party_pending': True, 'party_switch_reserved': True}, False),
    ({'manual_party_pending': True, 'battle_route': 0}, False),
    ({'manual_party_pending': True, 'spell_slot': 2}, False),
    ({'manual_party_pending': True, 'initial_support_pending': True}, False),
    ({'manual_party_pending': True, 'departure': 1, 'active': True}, False),
])
def test_manual_party_resume_is_initial_and_explicit(repo, profiles, updates, expected):
    invoke, add_run, path, _, _, launches, read_launch = profiles
    update_run(repo, finished=True)
    text = path.read_text().replace('support: {}', 'support: {mode: manual}')
    path.write_text(text + 'mirrored: true\nap_cost: 40\n')
    state = dict(wins=0, departure=0, usage={'counts': {}})
    state.update(updates)
    add_run('initial', **state)
    modes = invoke('resume-options')['modes']
    assert ('party' in modes) == expected
    invoke('control', 'initial', '0', 'party', run='initial', ok=expected)
    if expected:
        assert read_launch() == ['resume', 'initial', '--manual-party']
    else:
        assert not launches.exists()


@pytest.mark.parametrize('slot,repeatable', [(None, False), (3, True), (2, False)])
def test_routed_resume_options_require_a_verified_starting_slot(repo, profiles, slot, repeatable):
    invoke, add_run, path, *_ = profiles
    update_run(repo, finished=True)
    settings = yaml.safe_load(path.read_text())
    settings.update(mirrored=True, ap_cost=40, confirm_departure=True)
    settings['support']['routes'] = [
        dict(label='three', servant='B', party='party3', party_selection=3,
             actions=[dict(np=1)], min_np_level=1, min_level=1)]
    path.write_text(yaml.safe_dump(settings, allow_unicode=True))
    add_run('routed', verified_party_slot=slot, battle_route=0)
    modes = invoke('resume-options')['modes']
    assert 'support' in modes
    assert ('repeat' in modes) == repeatable


def test_stopped_run_is_settled_without_the_runner(repo, profiles):
    invoke, add_run, _, other, _, launches, _ = profiles
    update_run(repo, finished=True)
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        db.execute('UPDATE runs SET finished=1')
    add_run('cccc01', active=True, departure=3, wins=2)
    stopped = invoke()
    revision = stopped['unresolved'].pop('revision')
    assert stopped['unresolved'] == {'support': False, 'battle': True, 'loot': False, 'spell': False}
    assert revision > 0 and not stopped['canStart'] and 'unresolved' not in invoke(selected=other)

    def settle(*args, id='cccc01', at=revision, error='', **options):
        stderr = invoke('settle', id, '--revision', str(at), *args, ok=not error, **options)
        assert not error or error in stderr, stderr

    settle('--close', error='未確定の内容')
    settle('--victory', 'true', '--stock', '2', error='未確定の内容')
    settle('--victory', 'true', at=revision - 1, error='未確定の内容')
    settle('--victory', 'true', id='cccc02', error='台帳が変わりました')
    settle('--victory', 'true', selected=other, error='台帳が変わりました')
    assert invoke()['wins'] == 2
    settle('--victory', 'true', '--close')
    finished = invoke()
    assert finished['state'] == '終了' and finished['wins'] == 3 and finished['canStart']
    assert 'unresolved' not in finished
    settle('--victory', 'true', error='台帳が変わりました')
    assert not launches.exists()


def test_settlement_waits_for_the_runner_to_exit(repo, profiles, hold_runner):
    import fcntl

    invoke, add_run, *_ = profiles
    update_run(repo, finished=True)
    add_run('cccc01')
    revision = str(invoke()['unresolved']['revision'])
    with (repo / '.local/run.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        assert 'unresolved' not in invoke()
        invoke('settle', 'cccc01', '--revision', revision, '--close', ok=False)
    invoke('control', 'cccc01', '0', 'support')
    assert 'unresolved' not in invoke()


def test_failed_restart_shows_its_reason(repo, profiles):
    invoke, add_run, _, _, _, _, read_launch = profiles
    update_run(repo, finished=True)
    add_run('dddd01', finished=True)
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        db.execute("UPDATE events SET created=datetime('now','-1 hour') WHERE id='dddd01'")
    assert invoke()['detail'] == 'この周回は終了しました'
    invoke('control', 'dddd01', '0', 'start', '--digest', invoke('preflight')['digest'])
    read_launch()
    for _ in range(100):
        if invoke()['runId'] == 'dddd01':
            break
        time.sleep(.02)
    assert invoke()['detail'] == 'この周回は終了しました'
    pid_file, = (repo / '.local/monitor').glob('*/run.pid')
    with pid_file.with_suffix('.log').open('a') as log:
        log.write('Error: 入力 tap が許可されていません\n')
    failed = invoke()
    assert '開始できませんでした' in failed['detail'] and 'tap' in failed['detail']
    assert failed['state'] == '終了' and failed['canStart']


def test_close_unknown_battle_keeps_departure_and_wins(repo, profiles):
    invoke, add_run, profile, other, _, launches, _ = profiles
    update_run(repo, finished=True)
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        db.execute("update runs set finished=1 where id='test'")
    add_run('abcd01', active=True, wins=1, reason='手動停止')
    snapshot = invoke(run='abcd01')
    revision = snapshot['unresolved']['revision']
    args = ('close-unknown-battle', 'abcd01')
    flag = '--confirmed-outside-battle'
    invoke(*args, '--revision', str(revision), run='abcd01', ok=False)
    invoke(*args, '--revision', str(revision - 1), flag, run='abcd01', ok=False)
    invoke(*args, '--revision', str(revision), flag, selected=other, ok=False)
    assert invoke(selected=other)['canStart'] is False
    invoke(*args, '--revision', str(revision), flag, run='abcd01')
    assert not launches.exists()
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        state, finished = db.execute("select state, finished from runs where id='abcd01'").fetchone()
        events = [r[0] for r in db.execute("select event from events where id='abcd01' order by rowid")]
    run = json.loads(state)
    assert finished and not run['active']
    assert (run['departure'], run['wins']) == (2, 1)
    assert '勝敗不明' in run['reason']
    assert events[-1] == 'CloseUnknownBattle'
    assert 'Abort' not in events
    assert events.count('Victory') == 1
    assert invoke(selected=other)['canStart'] is True


@pytest.mark.parametrize('pending', [
    {'spell_slot': 1, 'spell_verified': False},
    {'initial_support_pending': True},
    {'usage': {'counts': {}, 'pending': 'gold'}},
])
def test_close_unknown_battle_refuses_other_pending_records(repo, profiles, pending):
    invoke, add_run, _, _, _, launches, _ = profiles
    update_run(repo, finished=True)
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        db.execute("update runs set finished=1 where id='test'")
    add_run('abcd01', active=True, reason='手動停止', **pending)
    revision = invoke(run='abcd01')['unresolved']['revision']
    invoke('close-unknown-battle', 'abcd01', '--revision', str(revision),
           '--confirmed-outside-battle', run='abcd01', ok=False)
    assert not launches.exists()
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        assert not db.execute("select finished from runs where id='abcd01'").fetchone()[0]


@pytest.mark.parametrize('bounded', [False, True])
def test_budget_stop_extension_revision_and_recovery_options(repo, default_profile, binary, native_runner, bounded):
    # The legacy fixture already has 11 wins. Preserve them and all 10 debits.
    profile = repo / 'examples/lancer-vi.yaml'
    text = re.sub(r"^apples: .*$", "apples: [{type: bronze, limit: 10}]", profile.read_text(), flags=re.M)
    profile.write_text(text.replace('runs: unlimited', 'runs: 12') if bounded else text)
    db = repo / '.local/runs.sqlite3'
    with sqlite3.connect(db) as con:
        data = json.loads(con.execute("select state from runs where id='test'").fetchone()[0])
        data.update(profile=run_profile(profile), digest='a' * 64, reason='[AP_NO_BUDGET] AP不足',
                    active=False, finished=False, wins=11, departure=11, last_victory=11,
                    repeat_support_pending=not bounded, usage={'counts': {'bronze': 10}})
        con.execute("update runs set state=?,finished=0 where id='test'", (json.dumps(data),))
        con.execute("insert into events(id,departure,event) values ('test',11,'Stop(AP_NO_BUDGET)')")
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    shutil.copy(native_runner, exe)
    (repo / '.local/digest').write_text('a' * 64 + '\n')
    base = [binary, '--root', repo, '--profile', profile, '--run', 'test']
    read = lambda: json.loads(subprocess.check_output(base, text=True))
    shown = read()
    assert shown['stopKind'] == 'budget_exhausted'
    assert shown['budgets'][0] == {'kind': 'bronze', 'limit': 10, 'left': 0, 'confirmed': 10, 'reserved': 0}
    old = shown['unresolved']['revision']
    change = lambda revision, fruit, count: subprocess.run(
        [*base, 'extend-apple-budget', 'test', '--revision', str(revision), '--fruit', fruit, '--additional', str(count)],
        capture_output=True)
    for fruit, count in [('bronze', 0), ('quartz', 4), ('silver', 4), ('bronze', 1000)]:
        assert change(old, fruit, count).returncode != 0
    assert change(old, 'bronze', 4).returncode == 0
    after = read()
    assert after['wins'] == after['departures'] == 11
    assert after['budgets'][0] == {'kind': 'bronze', 'limit': 14, 'left': 4, 'confirmed': 10, 'reserved': 0}
    assert change(old, 'bronze', 4).returncode != 0
    assert change(after['unresolved']['revision'], 'bronze', 4).returncode != 0
    options = json.loads(subprocess.check_output([*base, 'resume-options'], text=True))
    assert 'refill' in options['modes']
    assert ('repeat' in options['modes']) is not bounded
    # Budget mutation only changes ledger. A second, deliberately selected
    # control operation may launch the fixture runner but must pin revision.
    launched = repo / '.local/mock-launches'
    assert not launched.exists()
    resume = lambda revision: subprocess.run(
        [*base, 'control', 'test', str(options['pid']), 'refill', '--revision', str(revision)],
        capture_output=True, text=True, timeout=5)
    assert resume(old).returncode != 0
    assert not launched.exists()
    result = resume(after['unresolved']['revision'])
    assert result.returncode == 0, result.stderr
    for _ in range(100):
        if launched.exists():
            break
        time.sleep(.01)
    assert launched.read_text().splitlines() == [
        'resume', 'test', '--repeat-refill', '--expected-revision', str(after['unresolved']['revision'])]


@pytest.mark.parametrize('fruit,limit,spent,wins,pending,last_victory,expected', [
    ('silver', 3, 1, 11, True, 11, True),
    ('gold', 2, 1, 11, True, 11, True),
    ('silver', 3, 3, 11, True, 11, False),
    ('gold', 2, 2, 11, True, 11, False),
    ('gold', 0, 0, 11, True, 11, False),
    ('silver', 3, 1, 12, True, 12, False),
    ('silver', 3, 1, 11, False, 11, False),
    ('silver', 3, 1, 11, True, 10, False),
])
def test_bounded_refill_resume_keeps_explicit_original_fruit_budget(
    repo, default_profile, binary, native_runner, fruit, limit, spent, wins, pending, last_victory, expected,
):
    profile = repo / 'examples/lancer-vi.yaml'
    text = re.sub(r"^apples: .*$", f"apples: [{{type: {fruit}, limit: {limit}}}]", profile.read_text(), flags=re.M)
    profile.write_text(text.replace('runs: unlimited', 'runs: 12'))
    update_run(repo, profile=run_profile(profile), digest='a' * 64, reason='手動停止',
               active=False, finished=False, wins=wins, departure=wins,
               last_victory=last_victory, repeat_support_pending=pending, usage={'counts': {fruit: spent}})
    exe = repo / 'target/debug/fgo'
    exe.parent.mkdir(parents=True)
    shutil.copy(native_runner, exe)
    (repo / '.local/digest').write_text('a' * 64 + '\n')
    args = [binary, '--root', repo, '--profile', profile, '--run', 'test']
    options = json.loads(subprocess.check_output([*args, 'resume-options'], text=True))
    assert ('refill' in options['modes']) is expected
    if not expected:
        assert not (repo / '.local/mock-launches').exists()
        return
    shown = json.loads(subprocess.check_output(args, text=True))
    assert shown['budgets'][0]['left'] == limit - spent
    assert shown['budgets'][0]['kind'] == fruit
    assert shown['wins'] == shown['departures'] == wins
    revision = str(shown['unresolved']['revision'])
    subprocess.check_call([*args, 'control', 'test', str(options['pid']), 'refill', '--revision', revision])
    launched = repo / '.local/mock-launches'
    for _ in range(100):
        if launched.exists():
            break
        time.sleep(.01)
    assert launched.read_text().splitlines() == [
        'resume', 'test', '--repeat-refill', '--expected-revision', revision]
