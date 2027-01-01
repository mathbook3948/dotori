import { css } from "react-native-reanimated";
import { motion } from "../theme";
import { LIFT } from "./held";
import { TOGGLE_KNOB, TOGGLE_WIDTH } from "./look";

const TOGGLE_TRAVEL = TOGGLE_WIDTH - TOGGLE_KNOB - 4;

const fadeIn = css.keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });

const grow = css.keyframes({
  from: { transform: [{ scale: 1 }] },
  to: { transform: [{ scale: LIFT }] },
});

const glow = css.keyframes({
  "0%": { opacity: 0 },
  "25%": { opacity: 1 },
  "100%": { opacity: 0 },
});

const breathe = css.keyframes({
  "0%": { opacity: 1 },
  "50%": { opacity: 0.45 },
  "100%": { opacity: 1 },
});

const turn = css.keyframes({
  from: { transform: [{ rotate: "0deg" }] },
  to: { transform: [{ rotate: "360deg" }] },
});

const rise = css.keyframes({
  from: { transform: [{ scale: 0.92 }] },
  to: { transform: [{ scale: 1 }] },
});

export const moving = css.create({
  entering: {
    animationName: fadeIn,
    animationDuration: motion["message-enter"].duration,
    animationTimingFunction: motion["message-enter"].timingFunction,
    animationFillMode: "both",
  },
  breathing: {
    animationName: breathe,
    animationDuration: motion.working.duration,
    animationTimingFunction: motion.working.timingFunction,
    animationIterationCount: "infinite",
  },
  turning: {
    animationName: turn,
    animationDuration: motion.spin.duration,
    animationTimingFunction: motion.spin.timingFunction,
    animationIterationCount: "infinite",
  },
  scrim: {
    animationName: fadeIn,
    animationDuration: "160ms",
    animationFillMode: "both",
  },
  waited: {
    animationName: fadeIn,
    animationDelay: motion.sheet.duration,
    animationDuration: motion["message-enter"].duration,
    animationTimingFunction: motion["message-enter"].timingFunction,
    animationFillMode: "both",
  },
  sought: {
    animationName: glow,
    animationDelay: motion.glide.duration,
    animationDuration: motion.settle.duration,
    animationTimingFunction: motion.settle.timingFunction,
    animationFillMode: "both",
  },
  lifted: {
    animationName: grow,
    animationDuration: "220ms",
    animationTimingFunction: "ease-out",
    animationFillMode: "both",
  },
  thumb: {
    transitionProperty: ["left", "width"],
    transitionDuration: motion.switch.duration,
    transitionTimingFunction: motion.switch.timingFunction,
  },
  knobOff: {
    transform: [{ translateX: 0 }],
    transitionProperty: "transform",
    transitionDuration: motion.switch.duration,
    transitionTimingFunction: motion.switch.timingFunction,
  },
  knobOn: {
    transform: [{ translateX: TOGGLE_TRAVEL }],
    transitionProperty: "transform",
    transitionDuration: motion.switch.duration,
    transitionTimingFunction: motion.switch.timingFunction,
  },
  litOff: {
    opacity: 0,
    transitionProperty: "opacity",
    transitionDuration: motion.switch.duration,
    transitionTimingFunction: motion.switch.timingFunction,
  },
  litOn: {
    opacity: 1,
    transitionProperty: "opacity",
    transitionDuration: motion.switch.duration,
    transitionTimingFunction: motion.switch.timingFunction,
  },
  menu: {
    animationName: rise,
    animationDuration: "180ms",
    animationDelay: "40ms",
    animationTimingFunction: "ease-out",
    animationFillMode: "both",
  },
});
