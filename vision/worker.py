import sys
import json
import base64
import cv2
import numpy as np
from vision.support import Recognizer


def recognize(reader, png: bytes, catalog: dict) -> dict:
    image = cv2.imdecode(np.frombuffer(png, dtype=np.uint8), cv2.IMREAD_COLOR)
    if image is None:
        raise ValueError("invalid PNG")
    if reader.anchors(image):
        return dict(screen="support", rows=reader.rows(image, catalog))
    return dict(screen="unknown", rows=[])


def main():
    reader = Recognizer()
    try:
        for line in sys.stdin:
            request_id = None
            try:
                request = json.loads(line)
                request_id = request["id"]
                data = recognize(reader, base64.b64decode(request["pngBase64"], validate=True),
                                 request["catalog"])
            except Exception as error:
                data = {"error":str(error)}
            print(json.dumps(dict(id=request_id, **data),allow_nan=False),flush=True)
    finally:
        reader.close()


if __name__ == "__main__":
    main()
