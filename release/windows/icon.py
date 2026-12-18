"""Rasterize the existing RemotePC mark into an ICO without extra dependencies."""
from pathlib import Path
import struct
import zlib

def polygon(x, y, points):
    inside = False
    j = len(points) - 1
    for i, (xi, yi) in enumerate(points):
        xj, yj = points[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside

def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

def png(size):
    polygons = [[(7,12),(21,12),(17,17),(7,17)], [(7,21),(15,21),(11,26),(7,26)], [(23,12),(33,12),(21,28),(12,28)]]
    rows = bytearray()
    for y in range(size):
        rows.append(0)
        for x in range(size):
            sx, sy = (x + .5)*40/size, (y + .5)*40/size
            rounded = (min(sx,40-sx)>=8 or min(sy,40-sy)>=8 or (min(sx,40-sx)-8)**2+(min(sy,40-sy)-8)**2<=64)
            color = (255,152,98,255) if any(polygon(sx,sy,p) for p in polygons) else (32,27,25,255 if rounded else 0)
            rows.extend(color)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR",struct.pack(">IIBBBBB",size,size,8,6,0,0,0)) + chunk(b"IDAT",zlib.compress(rows)) + chunk(b"IEND",b"")

sizes = (16,32,48,256)
images = [png(size) for size in sizes]
header = struct.pack("<HHH",0,1,len(images))
offset = 6+16*len(images)
entries = bytearray()
for size, image in zip(sizes,images):
    entries.extend(struct.pack("<BBBBHHII",size%256,size%256,0,0,1,32,len(image),offset))
    offset += len(image)
Path(__file__).with_name("RemotePC.ico").write_bytes(header + entries + b"".join(images))
