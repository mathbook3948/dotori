import { expect, test } from "bun:test";
import { moved, shade, turnedDark } from "../tools/shade";

function bitmap(
  bits: 24 | 32,
  wide: number,
  dots: readonly number[],
): Uint8Array {
  const each = bits / 8;
  const from = 54;
  const row = Math.ceil((wide * each) / 4) * 4;
  const tall = dots.length / wide;
  const bmp = new Uint8Array(from + row * tall).fill(255);
  const write = new DataView(bmp.buffer);
  write.setUint32(10, from, true);
  write.setInt32(18, wide, true);
  write.setInt32(22, -tall, true);
  write.setUint16(28, bits, true);
  write.setUint32(30, 0, true);
  dots.forEach((dot, at) => {
    const start = from + Math.floor(at / wide) * row + (at % wide) * each;
    bmp.fill(dot, start, start + 3);
  });
  return bmp;
}

test("a picture's shade is the mean of its colors, whether or not it carries opacity", () => {
  expect(shade(bitmap(24, 2, [0, 100, 200, 100]))).toBe(100);
  expect(shade(bitmap(32, 2, [0, 100, 200, 100]))).toBe(100);
});

test("the filling at the end of each row is not read as color", () => {
  expect(shade(bitmap(24, 3, [0, 100, 200, 100, 100, 100]))).toBe(100);
});

test("a picture that is not plain full color is refused", () => {
  const few = bitmap(24, 1, [0]);
  new DataView(few.buffer).setUint16(28, 8, true);
  expect(() => shade(few)).toThrow();
  const packed = bitmap(32, 1, [0]);
  new DataView(packed.buffer).setUint32(30, 1, true);
  expect(() => shade(packed)).toThrow();
  expect(() => shade(bitmap(24, 2, [0, 0]).slice(0, 58))).toThrow();
});

test("a screen has turned dark once it is far darker than in light and has stopped changing", () => {
  expect(turnedDark(242, 242, 242)).toBe(false);
  expect(turnedDark(242, 242, 140)).toBe(false);
  expect(turnedDark(242, 140, 34)).toBe(false);
  expect(turnedDark(242, 34, 34)).toBe(true);
  expect(turnedDark(242, 238, 239)).toBe(false);
});

test("colors placed by masks are read from where the masks say, with opacity left out", () => {
  const from = 66;
  const bmp = new Uint8Array(from + 8);
  const write = new DataView(bmp.buffer);
  write.setUint32(10, from, true);
  write.setInt32(18, 2, true);
  write.setInt32(22, 1, true);
  write.setUint16(28, 32, true);
  write.setUint32(30, 3, true);
  write.setUint32(54, 0xff000000, true);
  write.setUint32(58, 0x00ff0000, true);
  write.setUint32(62, 0x0000ff00, true);
  bmp.set([255, 30, 60, 90, 255, 90, 60, 30], from);
  expect(shade(bmp)).toBe(60);
});

test("a screen has moved when more than a sliver of it changed by more than a shade", () => {
  const still = bitmap(
    24,
    20,
    Array.from({ length: 400 }, () => 200),
  );
  const fainter = bitmap(
    24,
    20,
    Array.from({ length: 400 }, () => 190),
  );
  const speck = bitmap(
    24,
    20,
    Array.from({ length: 400 }, (_, at) => (at === 0 ? 0 : 200)),
  );
  const line = bitmap(
    24,
    20,
    Array.from({ length: 400 }, (_, at) => (at < 20 ? 0 : 200)),
  );
  expect(moved(still, still)).toBe(false);
  expect(moved(still, fainter)).toBe(false);
  expect(moved(still, speck)).toBe(false);
  expect(moved(still, line)).toBe(true);
  expect(moved(still, still.slice(0, 100))).toBe(true);
});
