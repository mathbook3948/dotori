const ALPHABET =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function letter(triple: number, shift: number): string {
  return ALPHABET.charAt((triple >> shift) & 63);
}

export function encoded(bytes: Uint8Array): string {
  return Array.from({ length: Math.ceil(bytes.length / 3) }, (_, n) => {
    const at = n * 3;
    const left = bytes.length - at;
    const triple =
      ((bytes[at] ?? 0) << 16) |
      ((bytes[at + 1] ?? 0) << 8) |
      (bytes[at + 2] ?? 0);
    return (
      letter(triple, 18) +
      letter(triple, 12) +
      (left > 1 ? letter(triple, 6) : "=") +
      (left > 2 ? letter(triple, 0) : "=")
    );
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
