import { BlurView } from "expo-blur";
import type { ComponentRef, RefObject } from "react";
import { Pressable, type View } from "react-native";
import Animated, {
  useAnimatedProps,
  useAnimatedStyle,
  type useSharedValue,
} from "react-native-reanimated";
import { NEEDS_TARGET, VEIL, moving, sheets } from "../chat/look";
import { useScheme } from "../theme";

type Behind = RefObject<ComponentRef<typeof View> | null>;

export type Shown = ReturnType<typeof useSharedValue<number>>;

const Blurring = Animated.createAnimatedComponent(BlurView);

export function Veil({
  behind,
  leaving = false,
}: {
  readonly behind?: Behind | undefined;
  readonly leaving?: boolean;
}) {
  const styles = sheets[useScheme()];
  return (
    <>
      {leaving ? null : <Blur behind={behind} />}
      <Animated.View
        style={[styles.scrim, leaving ? moving.scrimLeaving : moving.scrim]}
        pointerEvents="none"
      />
    </>
  );
}

export function Away({
  testID,
  label,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly onPress: () => void;
}) {
  const styles = sheets[useScheme()];
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      style={styles.overlay}
      onPress={onPress}
    />
  );
}

function Blur({ behind }: { readonly behind: Behind | undefined }) {
  const styles = sheets[useScheme()];
  if (behind !== undefined) {
    return (
      <BlurView
        tint="default"
        intensity={VEIL}
        blurMethod="dimezisBlurViewSdk31Plus"
        blurTarget={behind}
        style={styles.overlay}
        pointerEvents="none"
      />
    );
  }
  return NEEDS_TARGET ? null : (
    <BlurView
      tint="default"
      intensity={VEIL}
      style={styles.overlay}
      pointerEvents="none"
    />
  );
}

export function VeilBy({
  testID,
  label,
  shown,
  behind,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly shown: Shown;
  readonly behind: Behind;
  readonly onPress: () => void;
}) {
  const styles = sheets[useScheme()];
  const blur = useAnimatedProps(() => ({ intensity: shown.get() * VEIL }));
  const dim = useAnimatedStyle(() => ({ opacity: shown.get() }));
  return (
    <>
      <Blurring
        tint="default"
        animatedProps={blur}
        blurMethod="dimezisBlurViewSdk31Plus"
        blurTarget={behind}
        style={styles.overlay}
        pointerEvents="none"
      />
      <Animated.View style={[styles.scrim, dim]} pointerEvents="none" />
      <Away testID={testID} label={label} onPress={onPress} />
    </>
  );
}
