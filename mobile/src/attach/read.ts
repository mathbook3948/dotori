const CHUNK = 0x8000;

export function encoded(bytes: Uint8Array): string {
  const chunks = Array.from(
    { length: Math.ceil(bytes.length / CHUNK) },
    (_, chunk) =>
      String.fromCharCode(
        ...bytes.subarray(chunk * CHUNK, (chunk + 1) * CHUNK),
      ),
  );
  return btoa(chunks.join(""));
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
