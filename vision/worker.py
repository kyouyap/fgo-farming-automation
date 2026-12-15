import sys
import json
import base64
import cv2
import numpy as np
from vision.support import Recognizer
from vision.scenes import scene
from vision.preview import preview
from vision.loot import read_loot


def recognize(reader, png: bytes, catalog: dict, pixels) -> dict:
    image = cv2.imdecode(np.frombuffer(png, dtype=np.uint8), cv2.IMREAD_COLOR)
    if image is None:
        raise ValueError("invalid PNG")
    h,w=image.shape[:2]
    mirrored = catalog.get("mirrored") is True
    if pixels != [0,0] and (pixels != [w,h] or w<=h or (not mirrored and image.std()<3)):
        raise ValueError("inactive or mismatched window")
    def with_loot(result):
        if result["screen"] == "loot" and catalog.get("loot") is not None:
            rect = result["geometry"]["rect"]
            # Result controls use the cards viewport in mirrored sessions.
            x, y, width, height = rect
            x = result.get("capture_origins", {}).get("cards", x)
            result["loot"] = read_loot(image[y:y + height, x:x + width], catalog)
        return result

    if pixels == [0, 0] or mirrored:
        # The same 868 x 440 pt window can move between 1x and 2x displays.
        saved = preview(reader, image, catalog)
        # Normalize only a proportionally resized landscape window. Keep
        # native pixel coordinates for input and for the final frame guard.
        if (mirrored and saved is None and (w,h) != (868,440)
                and 330 <= h <= 1320 and abs(w*440 - h*868) <= 868):
            saved = preview(reader, cv2.resize(image, (868,440), interpolation=cv2.INTER_AREA), catalog)
            if saved is not None:
                scale = (w/868, h/440)
                saved["geometry"]["rect"] = [
                    round(v * scale[i%2]) for i,v in enumerate(saved["geometry"]["rect"])]
                saved["capture_origins"] = {
                    k:round(v * scale[0]) for k,v in saved["capture_origins"].items()}
        if saved is not None:
            return with_loot(saved)
        if mirrored:
            raise ValueError(f"missing or mismatched mirroring calibration ({w}x{h}px)")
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
    return with_loot(result)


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
