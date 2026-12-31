import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { Piece } from "../link/link";
import { Pieces } from "../page/Pieces";
import { stepsInOrder } from "./stepOrder";

export function Steps({
  steps,
}: {
  readonly steps: readonly (readonly Piece[])[];
}) {
  const styles = useSheet();
  return (
    <View style={styles.formSteps}>
      {stepsInOrder(steps).map((step) => (
        <View key={step.id} style={styles.formStep}>
          <View style={styles.formStepNumber}>
            <Text style={styles.formStepNumberText}>{step.id}</Text>
          </View>
          <View style={styles.formField}>
            <Pieces pieces={step.pieces} />
          </View>
        </View>
      ))}
    </View>
  );
}
