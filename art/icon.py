"""Puts the rendered logo (art/out/logo.png, 1024 px) on the app icon's dark tile."""
import os
import bpy
import numpy as np

here = os.path.dirname(os.path.abspath(__file__))
logo = np.array(bpy.data.images.load(os.path.join(here, 'out/logo.png')).pixels[:], 'f').reshape(1024, 1024, 4)
y, x = np.mgrid[0:1024, 0:1024].astype('f')
half, r = 412, 186  # Apple's grid: an 824 px tile inside 1024
dx, dy = np.maximum(abs(x - 511.5) - half + r, 0), np.maximum(abs(y - 511.5) - half + r, 0)
tile = np.clip(r - np.hypot(dx, dy) + .5, 0, 1)
edge = np.clip(1 - abs(r - 3 - np.maximum(np.hypot(dx, dy), np.maximum(abs(x - 511.5), abs(y - 511.5)) - half + r)) / 3, 0, 1)
c = np.array([.045, .04, .036]) + (y / 1024)[..., None] * np.array([.10, .09, .08])
c = c + edge[..., None] * .14
a = logo[..., 3:]
c = logo[..., :3] * a + c * (1 - a)
im = bpy.data.images.new('i', 1024, 1024, alpha=True)
im.pixels = np.dstack([np.clip(c, 0, 1), tile]).astype('f').ravel()
im.filepath_raw, im.file_format = os.path.join(here, '../Resources/icon.png'), 'PNG'
im.save()
