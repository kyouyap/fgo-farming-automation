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
