import struct, sys
read = lambda p: [[struct.unpack("f", struct.pack("I", int(n)))[0] for n in l.split()] for l in open(p)]
a, b = read(sys.argv[1]), read(sys.argv[2])
for x, y in zip(a, b, strict=True):
    print("PROBE same bits:", x == y, "cosine: %.7f" % sum(p * q for p, q in zip(x, y)))
