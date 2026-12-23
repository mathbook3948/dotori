import type { ReactNode } from "react";
import { Modal } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { moving } from "../chat/look";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { Away, Veil } from "./Veil";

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
      <Veil />
      <Away testID="sheet-away" label={words.jobClose} onPress={onClose} />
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
