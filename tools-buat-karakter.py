#!/usr/bin/env python3
"""Karakter 2D orisinal sederhana (PNG alpha) untuk demo."""
from PIL import Image, ImageDraw

W, H = 256, 384
SKIN = (232, 178, 138, 255)
HAIR = (35, 30, 40, 255)
SHIRT = (20, 140, 150, 255)
PANTS = (45, 55, 90, 255)
SHOE = (30, 30, 35, 255)

def buat(nama, mata, mulut):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # kaki + sepatu
    d.rounded_rectangle([92, 272, 122, 352], 10, fill=PANTS)
    d.rounded_rectangle([134, 272, 164, 352], 10, fill=PANTS)
    d.rounded_rectangle([84, 348, 126, 368], 8, fill=SHOE)
    d.rounded_rectangle([130, 348, 172, 368], 8, fill=SHOE)
    # lengan
    d.rounded_rectangle([52, 168, 80, 262], 13, fill=SHIRT)
    d.rounded_rectangle([176, 168, 204, 262], 13, fill=SHIRT)
    d.ellipse([52, 252, 80, 282], fill=SKIN)
    d.ellipse([176, 252, 204, 282], fill=SKIN)
    # badan
    d.rounded_rectangle([76, 156, 180, 284], 22, fill=SHIRT)
    d.rounded_rectangle([76, 156, 180, 190], 22, fill=(16, 115, 125, 255))
    # kepala
    d.ellipse([66, 18, 190, 158], fill=SKIN)
    d.pieslice([62, 8, 194, 120], 180, 360, fill=HAIR)
    d.rounded_rectangle([62, 52, 194, 76], 12, fill=HAIR)
    # mata
    if mata == "kedip":
        d.line([92, 102, 112, 102], fill=HAIR, width=6)
        d.line([144, 102, 164, 102], fill=HAIR, width=6)
    else:
        d.ellipse([94, 90, 110, 114], fill=HAIR)
        d.ellipse([146, 90, 162, 114], fill=HAIR)
        d.ellipse([99, 94, 105, 102], fill=(255, 255, 255, 255))
        d.ellipse([151, 94, 157, 102], fill=(255, 255, 255, 255))
    # pipi + hidung
    d.ellipse([82, 116, 104, 132], fill=(240, 150, 130, 160))
    d.ellipse([152, 116, 174, 132], fill=(240, 150, 130, 160))
    d.line([128, 104, 124, 118], fill=(190, 130, 95, 255), width=4)
    # mulut
    if mulut == "buka":
        d.ellipse([112, 124, 144, 148], fill=(120, 45, 45, 255))
        d.ellipse([118, 136, 138, 148], fill=(210, 110, 110, 255))
    else:
        d.arc([106, 112, 150, 146], 15, 165, fill=(120, 60, 50, 255),
              width=6)
    img.save(nama)
    print(nama)

import os
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                      "examples"))
buat("karakter-senyum.png", "buka", "senyum")
buat("karakter-kedip.png", "kedip", "senyum")
buat("karakter-mulut.png", "buka", "buka")
