import type { ReactNode } from "react";
import { Modal, Pressable } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { moving, sheets } from "../chat/look";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";

export function Sheet({
  testID,
  onClose,
  children,
}: {
  readonly testID: string;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={onClose}
    >
      <Behind onClose={onClose} />
      <Animated.View
        style={[styles.sheetSpot, moving.sheet]}
        pointerEvents="box-none"
      >
        <SafeAreaView testID={testID} edges={["bottom"]} style={styles.sheet}>
          {children}
        </SafeAreaView>
      </Animated.View>
    </Modal>
  );
}

function Behind({ onClose }: { readonly onClose: () => void }) {
  const styles = sheets[useScheme()];
  return (
    <>
      <Animated.View style={[styles.scrim, moving.scrim]} />
      <Pressable
        testID="sheet-away"
        accessibilityRole="button"
        accessibilityLabel={words.jobClose}
        style={styles.overlay}
        onPress={onClose}
      />
    </>
  );
}
