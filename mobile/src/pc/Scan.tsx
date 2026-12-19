import { Ionicons } from "@expo/vector-icons";
import {
  type BarcodeScanningResult,
  type BarcodeSettings,
  CameraView,
} from "expo-camera";
import { useRouter } from "expo-router";
import { useState } from "react";
import { Pressable, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { done } from "../feel";
import { words } from "../words";
import { invited } from "./code";
import { SCAN_ICON, SCAN_INK, scanSheet as styles } from "./look";
import { draft } from ".";

const QR_ONLY: BarcodeSettings = { barcodeTypes: ["qr"] };

export function Scan() {
  const router = useRouter();
  const [taken, setTaken] = useState(false);

  function scanned({ data }: BarcodeScanningResult) {
    const code = invited(data);
    if (code === null) {
      return;
    }
    setTaken(true);
    draft.write(code);
    done();
    router.back();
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
        onBarcodeScanned={taken ? undefined : scanned}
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
