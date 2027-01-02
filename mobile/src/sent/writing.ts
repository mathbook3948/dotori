import type { Writing } from "./store";

declare const atob: (data: string) => string;
declare const Blob: new (
  parts?: readonly (Blob | Uint8Array<ArrayBuffer>)[],
  how?: { readonly type: string },
) => Blob;

const TYPES: ReadonlyMap<string, string> = new Map([
  ["png", "image/png"],
  ["jpg", "image/jpeg"],
  ["jpeg", "image/jpeg"],
  ["gif", "image/gif"],
  ["webp", "image/webp"],
]);

function bytesOf(data: string): Uint8Array<ArrayBuffer> {
  const said = atob(data);
  const bytes = new Uint8Array(said.length);
  for (let at = 0; at < said.length; at += 1) {
    bytes[at] = said.charCodeAt(at);
  }
  return bytes;
}

export function writing(name: string): Writing {
  let whole = new Blob();
  const type =
    TYPES.get(name.split(".").at(-1)?.toLowerCase() ?? "") ??
    "application/octet-stream";
  return {
    put(data) {
      whole = new Blob([whole, bytesOf(data)], { type });
    },
    // react-doctor-disable-next-line react-doctor/no-create-object-url-without-revoke
    done: () => URL.createObjectURL(whole),
    drop() {
      whole = new Blob();
    },
  };
}
