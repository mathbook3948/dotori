import { opened } from "../src/pc";

export function redirectSystemPath({ path }: { readonly path: string }) {
  return opened(path);
}
