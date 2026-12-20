import { requireOptionalNativeModule } from "expo";

type Stay = {
  readonly start: (title: string, text: string, channel: string) => boolean;
  readonly stop: () => void;
};

const native = requireOptionalNativeModule<Stay>("DotoriStay");

export function stayConnected(
  title: string,
  text: string,
  channel: string,
): boolean {
  return native?.start(title, text, channel) ?? false;
}

export function stopStaying() {
  native?.stop();
}
