"""Rebuild the MIT Sky Ruins template meshes. Only the GLBs ship with Forge."""

import json
import math
from pathlib import Path
from struct import pack


class Model:
    """Flat-shaded triangles, grouped by stone or light material."""

    def __init__(self):
        self.faces = {}

    def face(self, material, a, b, c, d=None):
        batch = self.faces.setdefault(material, [])
        batch.extend((a, b, c))
        if d is not None:
            batch.extend((a, c, d))

    def extrude(self, material, polygon, depth, z=0):
        """Extrude a convex counter-clockwise outline along Z."""
        front = [(x, y, z + depth / 2) for x, y in polygon]
        back = [(x, y, z - depth / 2) for x, y in polygon]
        for i in range(2, len(front)):
            self.face(material, front[0], front[i - 1], front[i])
            self.face(material, back[0], back[i], back[i - 1])
        for i in range(len(front)):
            self.face(material, front[i - 1], back[i - 1], back[i], front[i])

    def box(self, material, x, bottom, top, width, depth):
        left, right = x - width / 2, x + width / 2
        self.extrude(material, [(left, bottom), (right, bottom),
                                (right, top), (left, top)], depth)

    def arch(self, stone, height, inner, outer, depth):
        for sign in (-1, 1):
            x = sign * (inner + outer) / 2
            self.box(stone, x, -2, height, outer - inner, depth)
            self.box(stone, x, height - .16, height, outer - inner + .14, depth + .12)
            self.box(stone, x, -.5, .34, outer - inner + .28, depth + .25)

        def point(r, angle):
            return r * math.cos(angle), height + r * math.sin(angle)

        rgb, emission = stone
        trim = tuple(c * .86 for c in rgb), emission
        for i in range(16):
            a, b = math.pi * i / 16, math.pi * (i + 1) / 16
            self.extrude(trim if i % 3 == 0 else stone,
                         [point(inner, a), point(outer, a), point(outer, b), point(inner, b)],
                         depth + .03 * (i % 2))

    def save(self, name):
        blob = bytearray()
        materials, views, accessors, parts = [], [], [], []
        for i, ((rgb, emissive), vertices) in enumerate(self.faces.items()):
            materials.append(dict(emissiveFactor=emissive, pbrMetallicRoughness=dict(
                baseColorFactor=[*rgb, 1], metallicFactor=0, roughnessFactor=.78)))
            views.append(dict(buffer=0, byteOffset=len(blob), byteLength=len(vertices) * 12))
            for point in vertices:
                blob.extend(pack("<3f", *point))
            accessors.append(dict(bufferView=i, componentType=5126, count=len(vertices),
                                  type="VEC3", min=list(map(min, zip(*vertices))),
                                  max=list(map(max, zip(*vertices)))))
            parts.append(dict(attributes=dict(POSITION=i), material=i))
        doc = dict(asset=dict(version="2.0", generator="AutoForge Sky Ruins"), scene=0,
                   scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)],
                   meshes=[dict(name=name, primitives=parts)], materials=materials,
                   buffers=[dict(byteLength=len(blob))], bufferViews=views, accessors=accessors)
        data = json.dumps(doc, separators=(",", ":")).encode()
        data += b" " * (-len(data) % 4)
        header = pack("<4sIII4s", b"glTF", 2, 28 + len(data) + len(blob), len(data), b"JSON")
        payload = header + data + pack("<I4s", len(blob), b"BIN\0") + blob
        Path(__file__).with_name(name + ".glb").write_bytes(payload)


def ruins():
    violet = (.24, .16, .34), (.04, .02, .06)
    rose = (.64, .28, .40), (.12, .04, .06)
    arcade = Model()
    arcade.arch(violet, 1.9, 1.48, 2.32, 1.45)
    arcade.save("arcade")
    tower = Model()
    tower.arch(rose, 1.90, .68, 1.48, 1.5)
    for x in (-.86, .86):
        tower.box(rose, x, 2.92, 6.65, 1.12, 1.47)
    tower.box(rose, 0, 2.93, 4.01, 2.84, 1.62)
    tower.box(rose, 0, 6.09, 6.74, 2.84, 1.48)
    tower.box(rose, 0, 6.70, 6.85, 2.94, 1.57)
    tower.save("tower")


def beacon():
    light = Model()
    gold = (1, .72, .38), (1, .72, .45)

    def point(k, r, y):
        return r * math.cos(k * math.pi / 2), y, r * math.sin(k * math.pi / 2)

    shoulder = 1.32
    for i in range(4):
        a, b = point(i, .84, -.8), point(i + 1, .84, -.8)
        c, d = point(i, .38, shoulder), point(i + 1, .38, shoulder)
        stone = (.55, .45, .83), (.56, .36, .51) if i % 2 else (.38, .22, .54)
        light.face(stone, b, a, c, d)
        light.face(gold, d, c, (0, 1.78, 0))
        light.face(gold, a, b, (0, -.8, 0))
        light.face(gold, b, a, point(i, .84, -.75), point(i + 1, .84, -.75))
        # Thin luminous strips across the four vertical edges.
        low = [point(i + delta, .865, -.8) for delta in (-.016, .016)]
        high = [point(i + delta, .402, shoulder) for delta in (-.036, .036)]
        light.face(gold, low[1], low[0], high[0], high[1])
    light.save("beacon")


if __name__ == "__main__":
    ruins()
    beacon()
