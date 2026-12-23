import { type ReactNode, useSyncExternalStore } from "react";
import { Modal } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { moving } from "../chat/look";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { sheet } from "./store";
import { Away, Veil } from "./Veil";

export function Sheet({
  id,
  testID,
  onClose,
  children,
}: {
  readonly id: string;
  readonly testID: string;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  const leaving = useSyncExternalStore(
    sheet.subscribe,
    () => sheet.leaving(id),
    () => sheet.leaving(id),
  );
  const leave = () => sheet.leave(id, onClose);
  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={leave}
    >
      <Veil leaving={leaving} />
      <Away testID="sheet-away" label={words.jobClose} onPress={leave} />
      <Animated.View
        style={[styles.sheetSpot, leaving ? moving.sheetLeaving : moving.sheet]}
        pointerEvents="box-none"
      >
        <SafeAreaView testID={testID} edges={["bottom"]} style={styles.sheet}>
          {children}
        </SafeAreaView>
      </Animated.View>
    </Modal>
  );
}
