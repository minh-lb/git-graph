"""Locate only the requested words in a double-scale Tesseract TSV capture."""

import csv
import re
import sys
import unicodedata
from collections import defaultdict


def normalize(text):
    folded = unicodedata.normalize("NFKD", text.lower().replace("đ", "d"))
    return re.sub(r"[^a-z0-9]", "", folded)


lines = defaultdict(list)
with open(sys.argv[1], newline="", encoding="utf-8") as capture:
    for row in csv.reader(capture, delimiter="\t"):
        if len(row) != 12 or row[0] != "5":
            continue
        word = normalize(row[11])
        if word:
            x, y, width, height = map(int, row[6:10])
            lines[tuple(row[1:5])].append((word, x, y, x + width, y + height))

needles = [normalize(label) for label in sys.argv[2:] if normalize(label)]
for line in lines.values():
    text = "".join(word[0] for word in line)
    hit = next((needle for needle in needles if needle in text), None)
    if hit is None:
        continue
    offset = text.index(hit)
    end = offset + len(hit)
    position = 0
    boxes = []
    for word, *box in line:
        next_position = position + len(word)
        if position < end and next_position > offset:
            boxes.append(box)
        position = next_position
    # Undo the 2x preprocessing scale after taking the center.
    print((min(b[0] for b in boxes) + max(b[2] for b in boxes)) // 4,
          (min(b[1] for b in boxes) + max(b[3] for b in boxes)) // 4)
    break
else:
    sys.exit(1)
