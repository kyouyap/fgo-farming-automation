"""Check that damaged 868x440 recovery confirmations never expose a tap point."""
import argparse
import tempfile
import json
from pathlib import Path
import subprocess
from PIL import Image

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', required=True, type=Path)
parser.add_argument('--templates', required=True, type=Path)
parser.add_argument('base', type=Path, help="Directory with ap-bronze.png and ap-silver.png")
args = parser.parse_args()
base = args.base
with tempfile.TemporaryDirectory() as folder:
    target = Path(folder)
    frames = []
    for field, region in {
        'quantity': (332, 229, 533, 249),
        'current-ap': (438, 249, 525, 269),
        'projected-ap': (444, 283, 531, 303),
        'stock': (498, 99, 573, 123),
        'maximum': (616, 189, 650, 213),
        'button': (467, 333, 616, 376),
        'icon': (252, 100, 425, 170),
    }.items():
        image = Image.open(base / 'ap-bronze.png')
        color = image.getpixel((region[0], region[1]))
        image.paste(color, region)
        frame = target / f'hidden-{field}.png'
        image.save(frame)
        frames.append(frame)

    image = Image.open(base / 'ap-bronze.png')
    image.paste(Image.open(base / 'ap-silver.png').crop((344, 229, 532, 249)), (344, 229))
    frame = target / 'mislabelled-fruit.png'
    image.save(frame)
    frames.append(frame)

    image = Image.open(base / 'ap-bronze.png')
    image.paste(Image.open(base / 'ap-silver.png').crop((444, 283, 531, 303)), (444, 283))
    frame = target / 'inconsistent-projection.png'
    image.save(frame)
    frames.append(frame)

    run = subprocess.run([args.binary, '--templates', args.templates, *frames], check=True, capture_output=True, text=True)
    for frame, line in zip(frames, run.stdout.splitlines(), strict=True):
        row = json.loads(line)
        result = row['recognition']
        if row['frame'] != str(frame) or 'error' in result:
            raise ValueError(row)
        print(frame.name, result['screen'])
        if result['screen'] != 'unknown' or result['confirm_at'] is not None:
            raise ValueError(result)
