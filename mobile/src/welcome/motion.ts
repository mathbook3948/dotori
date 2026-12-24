import { css } from "react-native-reanimated";
import { feature, motion, spacing } from "../theme";

const GREET_FIRST = 400;
const GREET_EVERY = 1200;
const GREET_HEARD = 250;
const GREET_THINKS = 600;

const TILES = [feature.time, feature.web, feature.files] as const;

const fadeDown = css.keyframes({
  from: { opacity: 0, transform: [{ translateY: -spacing.md }] },
  to: { opacity: 1, transform: [{ translateY: 0 }] },
});

const rise = css.keyframes({
  from: { opacity: 0, transform: [{ translateY: spacing.rise }] },
  to: { opacity: 1, transform: [{ translateY: 0 }] },
});

const passing = css.keyframes({
  "0%": { opacity: 0 },
  "25%": { opacity: 1 },
  "75%": { opacity: 1 },
  "100%": { opacity: 0 },
});

const breathe = css.keyframes({
  "0%": { opacity: 0.35 },
  "50%": { opacity: 1 },
  "100%": { opacity: 0.35 },
});

function slide(from: number) {
  return css.keyframes({
    from: { opacity: 0, transform: [{ translateX: from }] },
    to: { opacity: 1, transform: [{ translateX: 0 }] },
  });
}

function arriving(delay: number) {
  return {
    animationName: rise,
    animationDuration: motion["message-enter"].duration,
    animationTimingFunction: motion["message-enter"].timingFunction,
    animationDelay: `${delay}ms`,
    animationFillMode: "both",
  } as const;
}

function asked(n: number) {
  return arriving(GREET_FIRST + GREET_EVERY * n);
}

function heard(n: number) {
  return GREET_FIRST + GREET_EVERY * n + GREET_HEARD;
}

function thinking(n: number) {
  return {
    animationName: passing,
    animationDuration: `${GREET_THINKS + GREET_HEARD}ms`,
    animationDelay: `${heard(n)}ms`,
    animationFillMode: "both",
  } as const;
}

function answered(n: number) {
  return arriving(heard(n) + GREET_THINKS);
}

function talk(n: 0 | 1 | 2) {
  return css.create({
    asked: asked(n),
    heard: arriving(heard(n)),
    thinking: thinking(n),
    answered: answered(n),
    tile: { backgroundColor: TILES[n] },
    breathing: {
      animationName: breathe,
      animationDuration: motion.working.duration,
      animationTimingFunction: motion.working.timingFunction,
      animationIterationCount: "infinite",
    },
  });
}

export const talks = [talk(0), talk(1), talk(2)] as const;

export type Talk = (typeof talks)[number];

export const moving = css.create({
  face: {
    animationName: fadeDown,
    animationDuration: motion.greet.duration,
    animationTimingFunction: motion.greet.timingFunction,
    animationFillMode: "both",
  },
  hello: arriving(140),
  what: arriving(220),
  foot: arriving(300),
  breathing: {
    animationName: breathe,
    animationDuration: motion.working.duration,
    animationTimingFunction: motion.working.timingFunction,
    animationIterationCount: "infinite",
  },
  forward: {
    animationName: slide(spacing.slide),
    animationDuration: motion.step.duration,
    animationTimingFunction: motion.step.timingFunction,
    animationFillMode: "both",
  },
  backward: {
    animationName: slide(-spacing.slide),
    animationDuration: motion.step.duration,
    animationTimingFunction: motion.step.timingFunction,
    animationFillMode: "both",
  },
});
