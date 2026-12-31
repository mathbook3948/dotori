import { useId } from "react";
import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { Sheet, SheetHead } from "./Sheet";
import { sheet } from "./store";

export type Ask = {
  readonly title: string;
  readonly yes: string;
  readonly no?: string;
};

export function Confirm({
  testID,
  ask,
  onYes,
  onClose,
}: {
  readonly testID: string;
  readonly ask: Ask;
  readonly onYes: () => void;
  readonly onClose: () => void;
}) {
  const styles = pageSheets[useScheme()];
  const id = useId();

  function agreed() {
    tick();
    sheet.leave(id, () => {
      onClose();
      onYes();
    });
  }

  return (
    <Sheet id={id} testID={`${testID}-ask`} onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.sheetHead}>
          <Text accessibilityRole="header" style={styles.sheetTitle}>
            {ask.title}
          </Text>
        </View>
      </SheetHead>
      <View style={styles.confirmButtons}>
        <Pressable
          testID={`${testID}-no`}
          accessibilityRole="button"
          onPress={() => sheet.leave(id, onClose)}
          style={styles.confirmNo}
        >
          <Text style={styles.confirmNoText}>{ask.no ?? words.cancel}</Text>
        </Pressable>
        <Pressable
          testID={`${testID}-yes`}
          accessibilityRole="button"
          onPress={agreed}
          style={styles.confirmYes}
        >
          <Text style={styles.confirmYesText}>{ask.yes}</Text>
        </Pressable>
      </View>
    </Sheet>
  );
}
