import { asksToSend } from "./typed";

declare const matchMedia: (query: string) => { readonly matches: boolean };

const TYPED_ON_KEYS = matchMedia("(pointer: fine)").matches;

export function sends(event: { readonly nativeEvent: object }): boolean {
  return TYPED_ON_KEYS && asksToSend(event.nativeEvent);
}
