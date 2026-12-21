import { BlurView } from "expo-blur";
import { GlassView } from "expo-glass-effect";
import type { ComponentRef, ReactNode, RefObject } from "react";
import type { View } from "react-native";
import type { Scheme } from "../theme";
import { FROST, GLASS, GLASS_IN, GLASS_OUT, type Sheet } from "./look";

export function Glass({
  styles,
  scheme,
  shape,
  shown,
  interactive = false,
  behind,
  children,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly shape:
    | "composer"
    | "menu"
    | "places"
    | "toLatestButton"
    | "roundButton"
    | "browserRound"
    | "browserMenu";
  readonly shown?: boolean | undefined;
  readonly interactive?: boolean;
  readonly behind?: RefObject<ComponentRef<typeof View> | null> | undefined;
  readonly children: ReactNode;
}) {
  if (GLASS) {
    return (
      <GlassView
        glassEffectStyle={
          shown === undefined ? "regular" : shown ? GLASS_IN : GLASS_OUT
        }
        isInteractive={interactive}
        style={styles[shape]}
      >
        {children}
      </GlassView>
    );
  }
  if (behind === undefined) {
    return (
      <BlurView
        tint={FROST[scheme]}
        intensity={FROST.intensity}
        style={[styles[shape], styles.frost]}
      >
        {children}
      </BlurView>
    );
  }
  return (
    <BlurView
      tint={FROST[scheme]}
      intensity={FROST.intensity}
      blurMethod="dimezisBlurViewSdk31Plus"
      blurTarget={behind}
      style={[styles[shape], styles.frost]}
    >
      {children}
    </BlurView>
  );
}
