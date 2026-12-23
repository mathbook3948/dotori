import { expect, test } from "bun:test";
import { shade, turnedDark } from "../tools/shade";

function bitmap(bits: 24 | 32, dots: readonly number[]): Uint8Array {
  const each = bits / 8;
  const from = 54;
  const bmp = new Uint8Array(from + dots.length * each);
  const write = new DataView(bmp.buffer);
  write.setUint32(10, from, true);
  write.setUint16(28, bits, true);
  dots.forEach((dot, at) => {
    bmp.fill(dot, from + at * each, from + at * each + 3);
    if (each === 4) {
      bmp[from + at * each + 3] = 255;
    }
  });
  return bmp;
}

test("a picture's shade is the mean of its colors, whether or not it carries opacity", () => {
  expect(shade(bitmap(24, [0, 100, 200, 100]))).toBe(100);
  expect(shade(bitmap(32, [0, 100, 200, 100]))).toBe(100);
});

test("a picture that is not full color is refused", () => {
  const bmp = bitmap(24, [0]);
  new DataView(bmp.buffer).setUint16(28, 8, true);
  expect(() => shade(bmp)).toThrow();
});

test("a screen has turned dark once it is far darker than in light and has stopped changing", () => {
  expect(turnedDark(242, 242, 242)).toBe(false);
  expect(turnedDark(242, 242, 140)).toBe(false);
  expect(turnedDark(242, 140, 34)).toBe(false);
  expect(turnedDark(242, 34, 34)).toBe(true);
  expect(turnedDark(242, 238, 239)).toBe(false);
});
