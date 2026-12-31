import { BlurView } from "expo-blur";
import { GlassView } from "expo-glass-effect";
import type { ComponentRef, ReactNode, RefObject } from "react";
import { View } from "react-native";
import type { Scheme } from "../theme";
import {
  FROST,
  GLASS,
  GLASS_IN,
  GLASS_OUT,
  PAINTS_GLASS,
  type Sheet,
} from "./look";

type Clipped = {
  [Name in keyof Sheet]: "overflow" extends keyof Sheet[Name] ? Name : never;
}[keyof Sheet];

type Shape = Exclude<
  | "composer"
  | "plate"
  | "name"
  | "menu"
  | "places"
  | "findGlass"
  | "toLatestButton"
  | "waitingPill"
  | "roundButton"
  | "browserRound"
  | "browserMenu",
  Clipped
>;

export function Glass({
  styles,
  scheme,
  shape,
  shown,
  interactive = false,
  behind,
  testID,
  children,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly shape: Shape;
  readonly shown?: boolean | undefined;
  readonly interactive?: boolean;
  readonly behind?: RefObject<ComponentRef<typeof View> | null> | undefined;
  readonly testID?: string | undefined;
  readonly children: ReactNode;
}) {
  if (GLASS) {
    return (
      <GlassView
        testID={testID}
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
  if (PAINTS_GLASS) {
    return (
      <View testID={testID} style={[styles.painted, styles[shape]]}>
        {children}
      </View>
    );
  }
  if (behind === undefined) {
    return (
      <BlurView
        testID={testID}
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
      testID={testID}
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
