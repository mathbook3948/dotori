import { tokens } from "../theme.gen";
import type { Frame, Point } from "./store";

const GAP = tokens.spacing.md;
const EDGE = tokens.spacing.sm;
const SIDE = tokens.spacing.lg;
export const LIFT = 1.04;

export type Band = { readonly top: number; readonly bottom: number };

export type Size = { readonly width: number; readonly height: number };

export type HeldPlace = {
  readonly band: Band;
  readonly lifts: boolean;
  readonly bubble: {
    readonly left: number;
    readonly top: number;
    readonly width: number;
  };
  readonly menu: { readonly left: number; readonly top: number };
};

function within(value: number, low: number, high: number): number {
  return Math.max(low, Math.min(value, high));
}

export function menuPlace(
  touch: Point,
  menu: Size,
  screen: { readonly width: number; readonly band: Band },
): HeldPlace["menu"] {
  const low = screen.band.top + EDGE;
  const high = screen.band.bottom - EDGE;
  const under = touch.y + GAP;
  return {
    left: within(
      touch.x - menu.width / 2,
      SIDE,
      Math.max(SIDE, screen.width - SIDE - menu.width),
    ),
    top: within(
      under + menu.height <= high ? under : touch.y - GAP - menu.height,
      low,
      Math.max(low, high - menu.height),
    ),
  };
}

export function pointerPlace(
  at: Point,
  menu: Size,
  screen: Size,
): HeldPlace["menu"] {
  return {
    left: within(at.x, EDGE, Math.max(EDGE, screen.width - EDGE - menu.width)),
    top: within(at.y, EDGE, Math.max(EDGE, screen.height - EDGE - menu.height)),
  };
}

export function heldPlace(
  held: { readonly frame: Frame; readonly touch: Point },
  side: "owner" | "assistant",
  menu: Size,
  screen: { readonly width: number; readonly band: Band },
): HeldPlace {
  const { frame, touch } = held;
  const { band } = screen;
  const low = band.top + EDGE;
  const high = band.bottom - EDGE;
  const farLeft = Math.max(SIDE, screen.width - SIDE - menu.width);
  const lowest = Math.max(low, high - menu.height);

  const tall = frame.height * LIFT;
  const grown = (tall - frame.height) / 2;

  if (tall + GAP + menu.height > high - low) {
    return {
      band,
      lifts: false,
      bubble: {
        left: frame.x,
        top:
          frame.height <= high - low
            ? within(frame.y, low, high - frame.height)
            : frame.y,
        width: frame.width,
      },
      menu: menuPlace(touch, menu, screen),
    };
  }

  const kept = within(frame.y - grown, low, high - tall);
  const under = kept + tall + GAP;
  const over = kept - GAP - menu.height;
  const fitsUnder = under + menu.height <= high;
  const top = fitsUnder || over >= low ? kept : lowest - GAP - tall;
  return {
    band,
    lifts: true,
    bubble: { left: frame.x, top: top + grown, width: frame.width },
    menu: {
      left:
        side === "owner"
          ? within(frame.x + frame.width - menu.width, SIDE, farLeft)
          : within(frame.x, SIDE, farLeft),
      top: fitsUnder ? under : over >= low ? over : lowest,
    },
  };
}
