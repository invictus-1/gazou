# Synthetic test images for Gazou 0.5 (no real photos): JPEGs with EXIF and GPS, a fake RAW, PNGs.
# 06-photo.heic is 02-photo.jpg saved by Windows' own HEIF encoder (WIC) and tagged orientation 6, so a
# viewer that ignores the tag shows it on its side. It is checked in rather than made here.
import io, struct, sys
from PIL import Image, ImageDraw
out = sys.argv[1]

def photo(w, h, hue, label):
    im = Image.new('RGB', (w, h))
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = y / h
        d.line([(0, y), (w, y)], fill=(int(40 + 180 * t * hue[0]), int(60 + 150 * (1 - t) * hue[1]), int(90 + 120 * hue[2])))
    d.rectangle([w * 0.1, h * 0.1, w * 0.45, h * 0.5], fill=(240, 240, 240))
    d.ellipse([w * 0.55, h * 0.45, w * 0.9, h * 0.9], fill=(30, 30, 30))
    d.text((w * 0.12, h * 0.12), label, fill=(0, 0, 0))
    # an "up" arrow so orientation mistakes show
    d.polygon([(w * 0.27, h * 0.6), (w * 0.2, h * 0.75), (w * 0.34, h * 0.75)], fill=(255, 0, 0))
    return im

def exif(gps=True, taken='2024:06:01 10:00:00'):
    e = Image.Exif()
    e[0x010F] = 'TestCam'
    e[0x0110] = 'Model 5'
    e[0x0112] = 1
    e[0x8769] = {0x9003: taken, 0xA002: 1600, 0xA003: 1200}
    if gps:
        e[0x8825] = {1: 'N', 2: (51.0, 30.0, 0.0), 3: 'W', 4: (0.0, 7.0, 30.0)}
    return e

for i, (hue, taken) in enumerate([((1, .3, .2), '2024:06:03 09:00:00'), ((.2, 1, .4), '2024:06:01 09:00:00'), ((.3, .4, 1), '2024:06:02 09:00:00')], 1):
    photo(1600, 1200, hue, f'photo {i}').save(f'{out}/0{i}-photo.jpg', quality=90, exif=exif(gps=(i == 1), taken=taken))
photo(800, 600, (1, 1, 0), 'png').save(f'{out}/04-still.png')

# A fake TIFF-based RAW (like NEF): IFD0 with Orientation 6, then a small and a large JPEG preview.
small = io.BytesIO(); photo(160, 120, (1, 0, 1), 'thumb').save(small, 'JPEG')
big = io.BytesIO(); photo(3000, 2000, (0, 1, 1), 'raw preview').save(big, 'JPEG', quality=85)
tiff = b'II*\x00' + struct.pack('<I', 8) + struct.pack('<H', 1) + struct.pack('<HHII', 0x0112, 3, 1, 6) + struct.pack('<I', 0)
open(f'{out}/05-camera.nef', 'wb').write(tiff + small.getvalue() + b'\x00' * 64 + big.getvalue() + b'\x00' * 128)
print('ok')
