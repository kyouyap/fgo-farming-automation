from vision.support import Recognizer, MASH
import cv2

DATA=MASH/"sidecar/cv-code/tests/test_data"

def test_jp_select():
    reader=Recognizer()
    try:
        image=cv2.imread(str(DATA/"screenshots/support/jp_select.png"))
        a,b="アルトリア・キャスター","マーリン"
        n,m="きみをいだく希望の星","永久に閉ざされた理想郷"
        for h in (1440,1080,720):
            frame=cv2.resize(image,(h*16//9,h),interpolation=cv2.INTER_AREA)
            def rows(name,np):
                return reader.rows(frame,dict(name=name,nps=[np]))
            pair=rows(a,n)+rows(b,m)
            assert [r['level'] for r in pair]==[100,92]
            assert all(r['skills']==[10]*3 for r in pair)
            assert rows(a,m)==[]
            both = reader.rows(frame, dict(candidates={b:[m], a:[n]}))
            assert sorted(r["name"] for r in both) == sorted([a,b])
            assert both[0]["y"] < both[1]["y"]
    finally:
        reader.close()

def test_skill_fixtures():
    reader=Recognizer()
    try:
        imgs=list((DATA/'screenshots/support').glob('jp*.png'))+[DATA/'stream/jp_orion_720.png']
        readings=[r['skills'] for p in imgs for r in reader.rows(cv2.imread(str(p)),{})]
        assert readings.count([10]*3)==9
        image=cv2.imread(str(imgs[-1]))
        image[510:580,800:985]=0
        assert reader.rows(image,{})[0]['skills']==[None]*3
        reader.session.store.load_templates(str(MASH/'src-tauri/resources/servers/cn/templates'),append=True)
        for p in (DATA/'support').glob('cn_skill_levels_*.png'):
            assert list(map(int,p.stem.split('_')[-3:])) in [r['skills'] for r in reader.rows(cv2.imread(str(p)),{})]
    finally:
        reader.close()


def test_identical_skills_different_players():
    reader = Recognizer()
    try:
        img = cv2.imread(str(DATA / 'screenshots/support/jp_select.png'))
        first = reader.rows(img, {})[0]
        # A different player header with the same servant skills and position.
        h, w = img.shape[:2]
        img[int(.30*h):int(.35*h), int(.25*w):int(.52*w)] = 0
        changed = reader.rows(img, {})[0]
        assert first['skills'] == changed['skills']
        assert first['fingerprint'] != changed['fingerprint']
    finally:
        reader.close()


def test_reject_mixed_or_ambiguous_anchor():
    from vision.support import same_row
    button = {"y": .404}
    item = {"rowRegion": {"y": .520}, "nameRegion": {"y": .50, "h": .04},
            "npRegion": {"y": .55, "h": .04}, "scoreAnchor": button}
    assert same_row(item, [button], (1440, 2560)) == button
    assert same_row(item, [{"y": .370}, {"y": .436}], (1440, 2560)) is None
    assert same_row(dict(item, npRegion={"y": .83, "h": .04}), [button], (1440, 2560)) is None
    assert same_row(dict(item, scoreAnchor={"y": .65}), [button], (1440, 2560)) is None


def test_uncertain_panel_is_not_owned(monkeypatch):
    from vision.support import anchors
    reader = Recognizer()
    try:
        img = cv2.imread(str(DATA / 'screenshots/support/jp_select.png'))
        monkeypatch.setattr(anchors, '_support_panel_kind_from_anchor', lambda *_: None)
        row = reader.rows(img, {})[0]
        assert row['panel'] is None and row['skills'] == [None] * 3
    finally:
        reader.close()
