const COMPOSING = 229;

export function asksToSave(pressed: object): boolean {
  return (
    Reflect.get(pressed, "key") === "s" &&
    (Reflect.get(pressed, "ctrlKey") === true ||
      Reflect.get(pressed, "metaKey") === true)
  );
}

export function asksToSend(pressed: object): boolean {
  return (
    Reflect.get(pressed, "key") === "Enter" &&
    Reflect.get(pressed, "shiftKey") !== true &&
    Reflect.get(pressed, "isComposing") !== true &&
    Reflect.get(pressed, "keyCode") !== COMPOSING
  );
}
