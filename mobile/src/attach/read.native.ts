import { File } from "expo-file-system";

export function base64Of(
  uri: string,
  _file: Blob | undefined,
): Promise<string> {
  return new File(uri).base64();
}
