declare const matchMedia: (query: string) => { readonly matches: boolean };

const TYPED_ON_KEYS = matchMedia("(pointer: fine)").matches;

const COMPOSING = 229;

export function sends(event: { readonly nativeEvent: object }): boolean {
  const pressed = event.nativeEvent;
  return (
    TYPED_ON_KEYS &&
    Reflect.get(pressed, "key") === "Enter" &&
    Reflect.get(pressed, "shiftKey") !== true &&
    Reflect.get(pressed, "isComposing") !== true &&
    Reflect.get(pressed, "keyCode") !== COMPOSING
  );
}
