"""Rebuild the committed Windows icons from the geometric Nexus logo (Pillow required)."""
from pathlib import Path
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parents[1]
scale = 4
image = Image.new("RGBA", (256 * scale, 256 * scale))
draw = ImageDraw.Draw(image)


def box(values):
    return tuple(value * scale for value in values)


draw.rounded_rectangle(box((8, 8, 248, 248)), 54 * scale, fill="#0a121b")
draw.ellipse(box((31, 31, 225, 225)), outline="#e7bf7c", width=10 * scale)
draw.polygon(
    [(x * scale, y * scale) for x, y in
     [(88, 173), (88, 83), (105, 83), (151, 144), (151, 83),
      (168, 83), (168, 173), (151, 173), (105, 112), (105, 173)]],
    fill="#e7bf7c",
)
draw.ellipse(box((179, 49, 215, 85)), fill="#0a121b")
draw.ellipse(box((186, 56, 208, 78)), fill="#70d6c8")
image = image.resize((256, 256), Image.Resampling.LANCZOS)
image.save(root / "assets/nexus.png")
image.save(root / "assets/nexus.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
