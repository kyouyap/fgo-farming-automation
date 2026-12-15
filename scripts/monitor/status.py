"""Read-only snapshot of the launcher, transaction journal and optional action log."""
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import time
import unicodedata

import yaml

ROOT = Path(__file__).resolve().parents[2]
ACTIONS = {
    'Scroll': '一覧を下へ', 'ScrollBack': '一覧を戻す', 'Refresh': '一覧を更新',
    'RefreshConfirm': '一覧更新を確定', 'Pick': 'サポートを選択', 'Start': '出撃',
    'Bond': '絆の確認', 'Exp': '経験値の確認', 'Loot': '報酬の確認',
    'SkipFriend': '申請をスキップ', 'Repeat': '連続出撃', 'RefillBottom': '回復一覧',
    'IncreaseFruit': 'りんごの個数を調整', 'Apple': 'りんごを選択', 'Confirm': '回復を確定', 'Skill': 'スキル',
    'MasterMenu': 'マスター画面', 'MasterSkill': 'マスタースキル',
    'EnemyTarget': '敵を選択', 'Target': '対象を選択', 'Attack': '攻撃開始',
    'Np': '宝具', 'Card': 'カード',
}
EVENTS = {'EnableSupportRoutes': '編成分岐を設定', 'ChooseRoute': '戦闘手順を選択',
          'Depart': '出撃', 'Victory': '勝利', 'RefreshSupport': 'サポート更新',
          'EnableBatchRefill': 'まとめ回復を設定', 'EnableFollowUp': '追撃設定を反映', 'Confirmed': 'AP回復', 'Stop': '停止', 'Finish': '終了', 'Abort': '中断',
          'Select': '回復を選択', 'Reserve': '回復を予約', 'ReserveBatch': '回復を予約',
          'Reconcile': '回復を照合', 'ManualRefill': '手動回復を記録'}


def process_matches(pid, run):
    if pid <= 1:
        return False
    cmd = subprocess.run(['/bin/ps', '-p', str(pid), '-o', 'command='],
                         capture_output=True, text=True, timeout=1).stdout.strip()
    base = 'fgo resume ' + run['id']
    return (cmd == base or cmd.startswith(base + ' ') or
            cmd in ('fgo run ' + run['path'], 'fgo run ' + run['path'] + ' --repeat-refill'))


def action(log, run_id, start):
    if not log.exists() or log.stat().st_mtime < start:
        return ''
    with log.open('rb') as f:
        f.seek(max(0, log.stat().st_size - 65536))
        lines = f.read().decode(errors='replace').splitlines()
    animation = None
    for line in reversed(lines):
        if line == '敵消滅タップ送信済み':
            return '敵消滅タップ送信済み'
        if line.startswith('絆画面の切り替わりを再確認'):
            return '絆画面の切り替わりを確認中'
        if line == '絆レベルアップ確認済み':
            return '絆レベルアップ'
        if line.startswith('Mission Control待機中'):
            return 'Mission Controlを閉じるまで入力待機'
        if line.startswith('Mission Control終了'):
            return 'ミラーリング画面を再確認中'
        if line in ("演出タップ送信済み", "スキル演出を高速化"):
            animation = '演出タップ送信済み'
        elif line.startswith('演出タップ見送り'):
            animation = '演出タップ見送り'
        if line.startswith(('座標タップ ', 'Error:', 'ランサー冠位研鑽戦Ⅵ /')):
            break
        if line.startswith(run_id + ' / ') and ' / Wave ' in line:
            name = line.split(' / ')[3].split('(')[0]
            if animation and name in ('Skill', 'MasterSkill'):
                return animation
            return ACTIONS.get(name, '')
    return ''


def snapshot(root=ROOT, check=process_matches):
    local = root / '.local'
    folder = local / 'verify2'
    profile = root / 'examples/lancer-vi.yaml'
    config = yaml.safe_load(profile.read_text())
    limits = {a['type']: a['limit'] for a in config['apples']}
    with sqlite3.connect((local / 'runs.sqlite3').as_uri() + '?mode=ro', uri=True, timeout=.5) as db:
        db.execute('BEGIN')
        # AppKit can return decomposed Japanese names for the same macOS path.
        normalized = unicodedata.normalize('NFC', str(profile))
        runs = [r for (state,) in db.execute('SELECT state FROM runs')
                if unicodedata.normalize('NFC', (r := json.loads(state))['path']) == normalized]
        if len(runs) != 1:
            raise ValueError('対象の台帳を特定できません')
        run = runs[0]
        rows = db.execute("SELECT datetime(created,'localtime'),event FROM events WHERE id=? ORDER BY rowid DESC LIMIT 12", (run['id'],)).fetchall()
        win = db.execute("SELECT datetime(created,'localtime') FROM events WHERE id=? AND event='Victory' ORDER BY rowid DESC LIMIT 1", (run['id'],)).fetchone()
    pidfile = folder / 'vi.pid'
    pid = int(pidfile.read_text().strip() or 0) if pidfile.exists() else 0
    live = check(pid, run)
    events = []
    started = None
    if live:
        started = time.strftime('%Y-%m-%d %H:%M:%S', time.localtime(pidfile.stat().st_mtime))
    start_entry = (started or '')[11:] + '  自動周回を起動'

    for stamp, event in rows:
        if started and stamp <= started:
            events.append(start_entry)
            started = None
        label = EVENTS.get(event.split('(')[0], '記録')
        entry = stamp[11:] + '  ' + label
        if not events or events[-1] != entry:
            events.append(entry)
    if started:
        events.append(start_entry)
    now = time.time()
    reason = run.get('reason', '')
    if reason == 'ミラーリング未接続・非表示・縦向き':
        reason = 'ミラーリング接続または横向き表示を確認できません。iPhoneのロック後に接続を確認してください'
    if 'mirroring calibration' in reason:
        reason = 'ミラーリングの表示サイズが登録画像と一致しません'
    if run['finished']:
        state, detail = '終了', 'この周回は終了しました'
    elif not live:
        stopped = rows and rows[0][1].startswith('Stop(')
        newer = stopped and pidfile.exists() and pidfile.stat().st_mtime > time.mktime(time.strptime(rows[0][0], '%Y-%m-%d %H:%M:%S')) + 1
        state = '停止'
        detail = reason if stopped and not newer and reason else '周回プロセスが見つかりません'
        log = folder / 'vi.log'
        if (newer or not stopped) and pidfile.exists() and log.exists() and log.stat().st_mtime >= pidfile.stat().st_mtime:
            with log.open('rb') as stream:
                stream.seek(max(0, log.stat().st_size - 4096))
                last = stream.read().decode(errors='replace').strip().splitlines()
            if last and last[-1].startswith("Error: "):
                detail = last[-1][7:180]
                if "Screen Recording is not granted" in detail:
                    detail = "画面収録の許可が必要です。システム設定で周回モニターを許可し、開き直してください"
                elif "Accessibility" in detail:
                    detail = "周回モニターのアクセシビリティ権限を確認してください"
                elif "timed out waiting on channel" in detail:
                    detail = "ミラーリングの接続がタイムアウトしました"
    else:
        start = pidfile.stat().st_mtime
        log = folder / 'vi.log'
        last = action(log, run['id'], start)
        age = int(max(0, now - max(start, log.stat().st_mtime if last else start)))
        state = '応答確認' if age >= 60 else '実行中'
        step = '戦闘中' if run.get('active') else '周回準備'
        if last in ('一覧を下へ', '一覧を戻す', '一覧を更新', '一覧更新を確定', 'サポートを選択'):
            step = 'サポート検索'
        elif last.startswith('絆') or last in ('経験値の確認', '報酬の確認', '申請をスキップ', '連続出撃'):
            step = 'リザルト'
        elif last in ('回復一覧', 'りんごの個数を調整', 'りんごを選択', '回復を確定'):
            step = 'AP回復'
        index = run.get('battle_route')
        routes = config.get('support', {}).get('routes', [])
        if step == '戦闘中' and type(index) is int and 0 <= index < len(routes):
            step += ' · ' + routes[index]['label']
        detail = (step + '  /  ' + last if last else '操作記録を待っています') + f'  ·  ログ更新{age}秒前'
    counts = run['usage']['counts']
    if run['finished'] or run['usage'].get('pending') or run['usage'].get('selection'):
        modes = []
    elif run.get('active'):
        modes = ['battle', 'results']
        if not live:
            detail = f"第{run['departure']}戦の勝敗未確定。{detail}。手動勝利後は報酬画面で「勝利後」を選択。AP回復中は要照合。"
    elif run['departure'] and run.get('last_victory', run['wins']) != run['departure']:
        modes = ['support']
        if not live:
            detail = '敗北・撤退後は通常のサポート選択から再開してください'
    else:
        modes = ['support', 'repeat', 'results', 'refill'] if run['wins'] else ['support']
    return dict(runId=run['id'], pid=pid, modes=modes, state=state, detail=detail, wins=run['wins'], departures=run['departure'],
                refresh=run.get('support_refreshes', 0), victory=win[0][5:16] if win else '未記録',
                left=[max(0, limits[k]-counts.get(k, 0)) for k in ('bronze','silver')],
                limits=[limits['bronze'], limits['silver']], events=events[:3],
                updated=time.strftime('%H:%M:%S'), quest=config['quest'])


if __name__ == '__main__':
    print(json.dumps(snapshot(), ensure_ascii=False))
