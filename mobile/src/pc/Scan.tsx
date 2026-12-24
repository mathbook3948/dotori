import {
  type BarcodeScanningResult,
  type BarcodeSettings,
  CameraView,
} from "expo-camera";
import { useRouter } from "expo-router";
import { View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { GlassButton } from "../chat/GlassButton";
import { words } from "../words";
import { HOME, invited } from "./code";
import { scanSheet as styles } from "./look";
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
        <View style={styles.close}>
          <GlassButton
            testID="close-scan"
            label={words.closeScan}
            icon="close"
            scheme="dark"
            onPress={close}
          />
        </View>
      </SafeAreaView>
    </View>
  );
}
