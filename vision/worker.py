import sys
import json
import base64
import cv2
import numpy as np
from vision.support import Recognizer
from vision.scenes import scene


def recognize(reader, png: bytes, catalog: dict, pixels) -> dict:
    image = cv2.imdecode(np.frombuffer(png, dtype=np.uint8), cv2.IMREAD_COLOR)
    if image is None:
        raise ValueError("invalid PNG")
    h,w=image.shape[:2]
    if pixels != [0,0] and (pixels != [w,h] or w<=h or image.std()<3):
        raise ValueError("inactive or mismatched window")
    # Remove symmetric black side bars only when they bound a 16:9 game.
    x=0
    if w/h>1.81:
        x=round((w-h*16/9)/2)
        if max(image[:,:x].mean(),image[:,w-x:].mean())>15:
            raise ValueError("unverified wide viewport")
    if abs((w-2*x)/h-16/9)>.04:
        raise ValueError("unknown viewport")
    result=scene(reader,image[:,x:w-x],catalog)
    result["geometry"]={"rect":[x,0,w-2*x,h]}
    return result


def main():
    reader = Recognizer()
    try:
        for line in sys.stdin:
            request_id = None
            try:
                request = json.loads(line)
                request_id = request["id"]
                data = recognize(reader, base64.b64decode(request["pngBase64"], validate=True),
                                 request["catalog"],request["pixels"])
            except Exception as error:
                data = {"error":str(error)}
            print(json.dumps(dict(id=request_id, **data),allow_nan=False),flush=True)
    finally:
        reader.close()


if __name__ == "__main__":
    main()
