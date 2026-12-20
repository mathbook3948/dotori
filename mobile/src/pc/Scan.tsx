import { Ionicons } from "@expo/vector-icons";
import {
  type BarcodeScanningResult,
  type BarcodeSettings,
  CameraView,
} from "expo-camera";
import { useRouter } from "expo-router";
import { Pressable, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { words } from "../words";
import { HOME, invited } from "./code";
import { SCAN_ICON, SCAN_INK, scanSheet as styles } from "./look";
import { draft, joined, scanning } from ".";

const QR_ONLY: BarcodeSettings = { barcodeTypes: ["qr"] };

export function Scan() {
  const router = useRouter();

  async function scanned({ data }: BarcodeScanningResult) {
    const code = invited(data);
    if (code === null || !scanning.take()) {
      return;
    }
    draft.write(code);
    router.back();
    if (await joined(code)) {
      router.dismissTo(HOME);
    }
  }

  function close() {
    router.back();
  }

  return (
    <View testID="screen" style={styles.screen}>
      <CameraView
        style={styles.camera}
        facing="back"
        barcodeScannerSettings={QR_ONLY}
        onBarcodeScanned={scanned}
      />
      <SafeAreaView style={styles.top} pointerEvents="box-none">
        <Pressable
          testID="close-scan"
          accessibilityRole="button"
          accessibilityLabel={words.closeScan}
          onPress={close}
          style={styles.close}
        >
          <Ionicons name="close" size={SCAN_ICON} color={SCAN_INK} />
        </Pressable>
      </SafeAreaView>
    </View>
  );
}
