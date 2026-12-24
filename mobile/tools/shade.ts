const DARKER = 60;
const STILL = 2;
const PLAIN = 0;
const MASKED = 3;
const MASKS = 54;
const APART = 24;
const SHARE = 200;

function colors(read: DataView, each: number): readonly number[] {
  const packed = read.getUint32(30, true);
  if (packed === PLAIN) {
    return [0, 1, 2];
  }
  if (packed !== MASKED || each !== 4) {
    throw new Error("the picture is not a plain full color bitmap");
  }
  return [0, 4, 8].map((step) => {
    const mask = read.getUint32(MASKS + step, true);
    const at = [0xff, 0xff00, 0xff0000, 0xff000000].indexOf(mask);
    if (at < 0) {
      throw new Error("the picture's colors are not one byte each");
    }
    return at;
  });
}

export function shade(bmp: Uint8Array): number {
  const read = new DataView(bmp.buffer, bmp.byteOffset, bmp.byteLength);
  const from = read.getUint32(10, true);
  const wide = read.getInt32(18, true);
  const tall = Math.abs(read.getInt32(22, true));
  const each = read.getUint16(28, true) / 8;
  const row = Math.ceil((wide * each) / 4) * 4;
  if (each < 3 || wide < 1 || tall < 1 || from + row * tall > bmp.byteLength) {
    throw new Error("the picture is not a plain full color bitmap");
  }
  const places = colors(read, each);
  let sum = 0;
  for (let down = 0; down < tall; down += 1) {
    for (let across = 0; across < wide; across += 1) {
      const at = from + down * row + across * each;
      for (const place of places) {
        sum += read.getUint8(at + place) / 3;
      }
    }
  }
  return sum / (wide * tall);
}

export function turnedDark(
  light: number,
  earlier: number,
  now: number,
): boolean {
  return now < light - DARKER && Math.abs(now - earlier) < STILL;
}

export function moved(before: Uint8Array, now: Uint8Array): boolean {
  if (before.length !== now.length) {
    return true;
  }
  let apart = 0;
  for (let at = 0; at < now.length; at += 1) {
    if (Math.abs((now[at] ?? 0) - (before[at] ?? 0)) > APART) {
      apart += 1;
    }
  }
  return apart * SHARE > now.length;
}
