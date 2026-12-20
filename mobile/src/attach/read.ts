const ALPHABET =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

const SHIFTS = [18, 12, 6, 0] as const;

export function encoded(bytes: Uint8Array): string {
  return Array.from({ length: Math.ceil(bytes.length / 3) }, (_, n) => {
    const kept = Math.min(3, bytes.length - n * 3);
    const triple =
      ((bytes[n * 3] ?? 0) << 16) |
      ((bytes[n * 3 + 1] ?? 0) << 8) |
      (bytes[n * 3 + 2] ?? 0);
    const letters = SHIFTS.slice(0, kept + 1)
      .map((shift) => ALPHABET.charAt((triple >> shift) & 63))
      .join("");
    return letters.padEnd(4, "=");
  }).join("");
}

export async function base64Of(
  _uri: string,
  file: Blob | undefined,
): Promise<string> {
  if (file === undefined) {
    throw new Error("the browser gave no file to read");
  }
  return encoded(new Uint8Array(await new Response(file).arrayBuffer()));
}
