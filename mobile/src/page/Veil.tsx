import { BlurView } from "expo-blur";
import type { ComponentRef, RefObject } from "react";
import { Pressable, type View } from "react-native";
import Animated, {
  useAnimatedProps,
  useAnimatedStyle,
  type useSharedValue,
} from "react-native-reanimated";
import { COLORS_UNBLURRED, NEEDS_TARGET, VEIL, sheets } from "../chat/look";
import { moving } from "../chat/motion";
import { useWide } from "../room";
import { useScheme } from "../theme";

type Behind = RefObject<ComponentRef<typeof View> | null>;

export type Shown = ReturnType<typeof useSharedValue<number>>;

const Blurring = Animated.createAnimatedComponent(BlurView);

export function Veil({ behind }: { readonly behind: Behind }) {
  const styles = sheets[useScheme()];
  return (
    <>
      <BlurView
        tint="default"
        intensity={VEIL}
        blurMethod="dimezisBlurViewSdk31Plus"
        blurTarget={behind}
        style={styles.overlay}
        pointerEvents="none"
      />
      <Animated.View
        style={[styles.scrim, moving.scrim]}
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

function BlurBy({
  shown,
  behind,
}: {
  readonly shown: Shown;
  readonly behind: Behind | undefined;
}) {
  const styles = sheets[useScheme()];
  const blur = useAnimatedProps(() => ({ intensity: shown.get() * VEIL }));
  if (behind !== undefined) {
    return (
      <Blurring
        tint="default"
        animatedProps={blur}
        blurMethod="dimezisBlurViewSdk31Plus"
        blurTarget={behind}
        style={styles.overlay}
        pointerEvents="none"
      />
    );
  }
  return NEEDS_TARGET ? null : (
    <Blurring
      tint="default"
      animatedProps={blur}
      style={styles.overlay}
      pointerEvents="none"
    />
  );
}

function Blurred({
  shown,
  behind,
}: {
  readonly shown: Shown;
  readonly behind: Behind | undefined;
}) {
  return COLORS_UNBLURRED ? (
    <FadedBlur shown={shown} />
  ) : (
    <BlurBy shown={shown} behind={behind} />
  );
}

function FadedBlur({ shown }: { readonly shown: Shown }) {
  const styles = sheets[useScheme()];
  const faded = useAnimatedStyle(() => ({ opacity: shown.get() }));
  return (
    <Blurring
      tint="default"
      intensity={VEIL}
      style={[styles.overlay, faded]}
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
  readonly behind?: Behind | undefined;
  readonly onPress: () => void;
}) {
  const styles = sheets[useScheme()];
  const wide = useWide();
  const dim = useAnimatedStyle(() => ({ opacity: shown.get() }));
  return (
    <>
      {wide ? null : <Blurred shown={shown} behind={behind} />}
      <Animated.View style={[styles.scrim, dim]} pointerEvents="none" />
      <Away testID={testID} label={label} onPress={onPress} />
    </>
  );
}
