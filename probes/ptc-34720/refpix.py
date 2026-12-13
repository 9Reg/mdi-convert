"""Answer key: save the mdi2tif TIFF page matching an MDI 34720 page as /s/out/<base>-p<idx>.npy (H,W,3 uint8).
usage: refpix.py <base> [page,...]   (no pages: list the 34720 pages)"""
import sys, os, struct
import numpy as np
from PIL import Image
from mdiwalk import pages
Image.MAX_IMAGE_PIXELS = 1 << 30
base = sys.argv[1]
mdi = '/m/%s.mdi' % base; tif = '/m/mdi2tif/%s.tif' % base
pl = [(p['index'], p['tags'].get(259, [0])[0], p['tags'].get(256), p['tags'].get(257)) for p in pages(mdi)]
if len(sys.argv) < 3:
    for x in pl:
        if x[1] == 34720: print(x)
    sys.exit()
want = [int(x) for x in sys.argv[2].split(',')]
im = Image.open(tif)
for i in want:
    im.seek(i); a = np.asarray(im.convert('RGB'))
    print(i, pl[i], a.shape)
    np.save('/s/out/%s-p%d.npy' % (base, i), a)
