import json
import os
import sqlite3
import time
import unicodedata

import pytest

from scripts.monitor.reference_status import snapshot


@pytest.fixture
def repo(tmp_path):
    tmp_path = tmp_path / "プロジェクト"
    profile = tmp_path / 'examples/lancer-vi.yaml'
    profile.parent.mkdir(parents=True)
    profile.write_text('quest: 研鑽戦Ⅵ\napples: [{type: bronze, limit: 200}, {type: silver, limit: 10}]')
    folder = tmp_path / '.local/verify2'
    folder.mkdir(parents=True)
    pid = folder / 'vi.pid'
    pid.write_text('12345')
    os.utime(pid, (time.time()-100,)*2)
    run = dict(id='test', path=str(profile), finished=False, wins=3, departure=3,
               reason='手動停止', usage={'counts': {'bronze': 7}})
    with sqlite3.connect(folder.parent / 'runs.sqlite3') as db:
        db.execute('CREATE TABLE runs(id TEXT PRIMARY KEY,state TEXT NOT NULL,finished INTEGER NOT NULL)')
        db.execute('CREATE TABLE events(id TEXT, departure INTEGER, event TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP)')
        db.execute('INSERT INTO runs VALUES(?,?,0)', ('test', json.dumps(run)))
        db.executemany('INSERT INTO events(id,departure,event) VALUES("test",3,?)',
                       [('Victory',), ('Stop("手動停止")',)])
    return tmp_path


def test_mission_control_wait_and_resume(repo):
    log = repo / '.local/verify2/vi.log'
    log.write_text('test / 3周 / Wave None / Scroll / 使用・予約 {}\nMission Control待機中 入力を保留\n')
    assert '入力待機' in snapshot(repo, lambda *_: True)['detail']
    with log.open('a') as f:
        f.write('Mission Control終了 画面を再確認\n')
    assert '再確認中' in snapshot(repo, lambda *_: True)['detail']


def test_dead_pid_keeps_history_and_budget(repo):
    data = snapshot(repo, lambda *_: False)
    assert data['state'] == '停止' and data['detail'] == '手動停止'
    assert data['left'] == [193, 10] and data['wins'] == 3
    assert data['events'][0].endswith('停止')


def test_live_ignores_old_stop_and_stale_log_warns(repo):
    log = repo / '.local/verify2/vi.log'
    log.write_text('test / 3周 / Wave None / Scroll / 使用・予約 {}\n')
    data = snapshot(repo, lambda *_: True)
    assert data['state'] == '実行中' and '一覧を下へ' in data['detail']
    os.utime(log, (time.time()-70,)*2)
    assert snapshot(repo, lambda *_: True)['state'] == '応答確認'
    log.write_text('test / 3周 / Wave None / Scroll / 使用・予約 {}\n座標タップ 高速版\n')
    assert '一覧を下へ' not in snapshot(repo, lambda *_: True)['detail']


def test_equivalent_japanese_path(repo):
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        state = json.loads(db.execute('SELECT state FROM runs').fetchone()[0])
        state['path'] = unicodedata.normalize('NFD', state['path'])
        db.execute('UPDATE runs SET state=?', (json.dumps(state),))
    assert snapshot(repo, lambda *_: False)['wins'] == 3


def test_new_launcher_start_is_above_previous_stop(repo):
    pid = repo / '.local/verify2/vi.pid'
    pid.touch()
    data = snapshot(repo, lambda *_: True)
    assert data['events'][0].endswith('自動周回を起動')
    assert data['events'][1].endswith('停止')


def test_animation_tap_only_updates_the_corresponding_skill(repo):
    log = repo / '.local/verify2/vi.log'
    log.write_text('test / 3周 / Wave Some(1) / Skill(1, 1) / 使用・予約 {}\nスキル演出を高速化\n')
    assert '演出タップ' in snapshot(repo, lambda *_: True)['detail']
    with log.open('a') as f:
        f.write('test / 3周 / Wave Some(1) / Attack / 使用・予約 {}\n')
    assert '演出タップ' not in snapshot(repo, lambda *_: True)['detail']


def test_unresolved_battle_never_offers_refill_or_support(repo):
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        run = json.loads(db.execute('SELECT state FROM runs').fetchone()[0])
        run.update(active=True, departure=4)
        db.execute('UPDATE runs SET state=?', (json.dumps(run),))
    status = snapshot(repo, lambda *_: False)
    assert status['modes'] == ['battle', 'results']
    assert '第4戦の勝敗未確定' in status['detail']
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        run.update(active=False, last_victory=3)
        db.execute('UPDATE runs SET state=?', (json.dumps(run),))
    assert snapshot(repo, lambda *_: False)['modes'] == ['support']


def test_only_sent_animation_shows_as_sent(repo):
    log = repo / '.local/verify2/vi.log'
    for result in ('演出タップ送信済み', '演出タップ見送り'):
        log.write_text(f'test / 3周 / Wave Some(1) / MasterSkill(1) / 使用・予約 {{}}\n{result}\n演出確認処理完了 スキル送信後 800ms\n')
        assert result in snapshot(repo, lambda *_: True)['detail']


def test_bond_transition_and_level_up(repo):
    log = repo / '.local/verify2/vi.log'
    log.write_text('絆画面の切り替わりを再確認（未送信）\n')
    assert '切り替わり' in snapshot(repo, lambda *_: True)['detail']
    log.write_text('絆レベルアップ確認済み\n')
    assert '絆レベルアップ' in snapshot(repo, lambda *_: True)['detail']


def test_verified_manual_use_exhausts_budget_without_negative_remainder(repo):
    with sqlite3.connect(repo / '.local/runs.sqlite3') as db:
        state = json.loads(db.execute('SELECT state FROM runs').fetchone()[0])
        state['usage']['counts']['bronze'] = 201
        db.execute('UPDATE runs SET state=?', (json.dumps(state),))
        db.execute('INSERT INTO events(id,event) VALUES(?,?)', ('test', 'ManualRefill'))
    data = snapshot(repo, lambda *_: False)
    assert data['left'] == [0, 10]
    assert data['events'][0].endswith('手動回復を記録')
