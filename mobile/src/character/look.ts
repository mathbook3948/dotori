import { StyleSheet } from "react-native";
import { css } from "react-native-reanimated";
import { FEET } from "../character.gen";
import { motion } from "../theme";

export const SQUARE = 512;
export const EYE_CONTRAST = 3;

const BLINKS = [1.2, 5.6, 5.82, 10.4] as const;
const BLINK = 0.16;
const SHUT = 0.08;
const LOOKS = [
  { from: 2.6, until: 4.2, side: 1 },
  { from: 7.4, until: 9.0, side: -1 },
] as const;
const TURN = 0.5;
const LOOK = 16;
const TILT = 4;

const IDLE_SECONDS = Number.parseFloat(motion.idle.duration) / 1000;

function at(seconds: number): string {
  return `${((seconds / IDLE_SECONDS) * 100).toFixed(2)}%`;
}

function blinks() {
  return Object.fromEntries([
    ["0%", { transform: [{ scaleY: 1 }] }],
    ["100%", { transform: [{ scaleY: 1 }] }],
    ...BLINKS.flatMap((start) => [
      [at(start), { transform: [{ scaleY: 1 }] }],
      [at(start + BLINK / 2), { transform: [{ scaleY: SHUT }] }],
      [at(start + BLINK), { transform: [{ scaleY: 1 }] }],
    ]),
  ]);
}

function looks(side: number) {
  const unit = side / SQUARE;
  return Object.fromEntries([
    ["0%", { transform: [{ translateX: 0 }] }],
    ["100%", { transform: [{ translateX: 0 }] }],
    ...LOOKS.flatMap((look) => {
      const aside = { transform: [{ translateX: LOOK * look.side * unit }] };
      const ahead = { transform: [{ translateX: 0 }] };
      return [
        [at(look.from), ahead],
        [at(look.from + TURN), aside],
        [at(look.until), aside],
        [at(look.until + TURN), ahead],
      ];
    }),
  ]);
}

function tilts() {
  return Object.fromEntries([
    ["0%", { transform: [{ rotate: "0deg" }] }],
    ["100%", { transform: [{ rotate: "0deg" }] }],
    ...LOOKS.flatMap((look) => {
      const aside = { transform: [{ rotate: `${-TILT * look.side}deg` }] };
      const ahead = { transform: [{ rotate: "0deg" }] };
      return [
        [at(look.from), ahead],
        [at(look.from + TURN), aside],
        [at(look.until), aside],
        [at(look.until + TURN), ahead],
      ];
    }),
  ]);
}

function share(of: number): string {
  return `${((of / SQUARE) * 100).toFixed(2)}%`;
}

function idle(name: ReturnType<typeof css.keyframes>) {
  return {
    animationName: name,
    animationDuration: motion.idle.duration,
    animationTimingFunction: motion.idle.timingFunction,
    animationIterationCount: "infinite",
  } as const;
}

export function moves(side: number) {
  return css.create({
    tilting: {
      ...idle(css.keyframes(tilts())),
      transformOrigin: `50% ${share(FEET)}`,
    },
    looking: idle(css.keyframes(looks(side))),
    blinking: {
      ...idle(css.keyframes(blinks())),
      transformOrigin: "50% 50%",
    },
  });
}

export const still = css.create({
  tilting: { opacity: 1 },
  looking: { opacity: 1 },
  blinking: { opacity: 1 },
});

export const sheet = StyleSheet.create({
  piece: { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 },
});
