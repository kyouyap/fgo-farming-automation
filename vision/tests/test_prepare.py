from scripts.prepare import verify
from pathlib import Path
def test_wrong_sha(tmp_path):
    assert not verify(tmp_path, "0"*40)
    assert not verify(Path("."), "0"*40)
