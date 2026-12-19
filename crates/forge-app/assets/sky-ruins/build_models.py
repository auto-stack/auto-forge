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
            self.box(stone, x, -3, height, outer - inner, depth)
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


def skyline():
    """Two staggered rows of faceted rock behind the walkable platform."""
    model = Model()
    for row, heights in enumerate([
        [2.6, 2.3, 1.8, .75, .35, .15, .8, 2.45, 1.6, 2.75, 2.3],
        [1.9, .9, .5, .15, -.45, -.8, -.2, .5, .65, .25, 1.25],
    ]):
        shade = [(.31, .19, .42), (.15, .10, .24)][row]
        stone = shade, (.025, .012, .04)
        for index, y in enumerate(heights):
            x = 3.3 * (index - 5) + row * .65
            z = -8.5 + row * 7 + math.cos(index * 8)
            angle = .32 * math.sin(index + row)

            def ring(radius, height, dx):
                return [(x + dx + radius * math.cos(angle + k * math.pi / 3), height,
                         z + radius * math.sin(angle + k * math.pi / 3)) for k in range(6)]

            foot = ring(2.9, -9, 0)
            shoulder = ring(2.15, y - .7, -.27)
            crown = ring(1.35, y, .18)
            for i in range(6):
                for bottom, top in [(foot, shoulder), (shoulder, crown)]:
                    model.face(stone, bottom[i], bottom[i-1], top[i-1], top[i])
                model.face(stone, crown[i], crown[i-1], (x + .18, y, z))
    model.save("skyline")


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
        # Wrap the luminous seam around each corner to avoid edge-on gaps.
        for sign in (-1, 1):
            def edge(radius, y):
                corner = point(i, radius, y)
                adjacent = point(i + sign, radius, y)
                return tuple(v + .035 * (w - v) for v, w in zip(corner, adjacent))

            strip = [point(i, .848, -.8), edge(.848, -.8),
                     edge(.388, shoulder), point(i, .388, shoulder)]
            light.face(gold, *(strip[::-1] if sign > 0 else strip))
    light.save("beacon")


if __name__ == "__main__":
    ruins()
    skyline()
    beacon()
