import { POINTED } from "../pointer";
import { asksToSend } from "./typed";

export function sends(event: { readonly nativeEvent: object }): boolean {
  return POINTED && asksToSend(event.nativeEvent);
}
