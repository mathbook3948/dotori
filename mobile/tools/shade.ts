const DARKER = 60;
const STILL = 2;

export function shade(bmp: Uint8Array): number {
  const read = new DataView(bmp.buffer, bmp.byteOffset, bmp.byteLength);
  const from = read.getUint32(10, true);
  const each = read.getUint16(28, true) / 8;
  if (each < 3 || from >= bmp.byteLength) {
    throw new Error("the picture is not a full color bitmap");
  }
  const dots = Math.floor((bmp.byteLength - from) / each);
  let sum = 0;
  for (let dot = 0; dot < dots; dot += 1) {
    const at = from + dot * each;
    sum +=
      (read.getUint8(at) + read.getUint8(at + 1) + read.getUint8(at + 2)) / 3;
  }
  return sum / dots;
}

export function turnedDark(
  light: number,
  earlier: number,
  now: number,
): boolean {
  return now < light - DARKER && Math.abs(now - earlier) < STILL;
}
