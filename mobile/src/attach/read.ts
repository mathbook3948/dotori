import { encoded } from "./base64";

export async function base64Of(
  _uri: string,
  file: Blob | undefined,
): Promise<string> {
  if (file === undefined) {
    throw new Error("the browser gave no file to read");
  }
  return encoded(new Uint8Array(await new Response(file).arrayBuffer()));
}
