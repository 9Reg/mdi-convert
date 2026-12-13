"""The made-up JPEGs of src/marks/jpeg/tests.rs -> tests/data/jpeg/ (Pillow; no private input).
usage: python3 -I -B jpeg_fixtures.py <repo>/tests/data/jpeg
Each is 24 x 16 of one pattern: r = 10 x, g = 15 y, b = 5 (x + y) (grey: its r; CMYK: c = 255 - r,
m = 255 - g, y = 255 - b, k = 0). Prints each file's size and SHA-256. Made 2026-12-04 with Pillow
13.0.0 and its libjpeg-turbo 8.0 (macOS); the files are committed, so the tests never run this."""
import sys, os, hashlib
from PIL import Image

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
W, H = 24, 16
rgb = Image.new('RGB', (W, H))
rgb.putdata([(10 * x, 15 * y, 5 * (x + y)) for y in range(H) for x in range(W)])
grey = rgb.getchannel('R')
cmyk = Image.new('CMYK', (W, H))
cmyk.putdata([(255 - 10 * x, 255 - 15 * y, 255 - 5 * (x + y), 0) for y in range(H) for x in range(W)])


def exif(o):
    e = Image.Exif()
    e[0x0112] = o
    return e.tobytes()


made = {
    'baseline.jpg': (rgb, dict(quality=95, subsampling=0)),
    'progressive.jpg': (rgb, dict(quality=95, subsampling=0, progressive=True)),
    'subsampled.jpg': (rgb, dict(quality=95, subsampling=2)),
    'grey.jpg': (grey, dict(quality=95)),
    'cmyk.jpg': (cmyk, dict(quality=95)),
    'orientation1.jpg': (rgb, dict(quality=95, subsampling=0, exif=exif(1))),
    'orientation6.jpg': (rgb, dict(quality=95, subsampling=0, exif=exif(6))),
}
for name, (im, kw) in made.items():
    p = os.path.join(out, name)
    im.save(p, 'JPEG', **kw)
    b = open(p, 'rb').read()
    print(name, len(b), hashlib.sha256(b).hexdigest())
