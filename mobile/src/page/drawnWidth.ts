import { FONT } from "../font";
import { typography } from "../theme";

type Pen = {
  font: string;
  readonly measureText: (text: string) => { readonly width: number };
};

declare const OffscreenCanvas:
  | (new (
      width: number,
      height: number,
    ) => {
      getContext(kind: "2d"): Pen | null;
    })
  | undefined;

const pen =
  typeof OffscreenCanvas === "undefined"
    ? null
    : new OffscreenCanvas(1, 1).getContext("2d");

export function boldWidth(
  text: string,
  size: number = typography.small.fontSize,
): number {
  if (pen === null) {
    return 0;
  }
  pen.font = `600 ${size}px "${FONT}"`;
  return Math.ceil(pen.measureText(text).width);
}
