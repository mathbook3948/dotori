import { useId } from "react";
import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { useWide } from "../room";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { Sheet, SheetHead } from "./Sheet";
import { sheet } from "./store";

export type Ask = {
  readonly name?: string;
  readonly title: string;
  readonly yes: string;
  readonly no?: string;
};

function titleOf({ name, title }: Ask, wide: boolean): string {
  return wide || name === undefined ? title : `${name}: ${title}`;
}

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
  const wide = useWide();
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
        <View style={wide ? styles.confirmHeadWide : styles.sheetHead}>
          <Text
            accessibilityRole="header"
            style={wide ? styles.confirmTitleWide : styles.sheetTitle}
          >
            {titleOf(ask, wide)}
          </Text>
          {wide && ask.name !== undefined ? (
            <Text testID={`${testID}-name`} style={styles.confirmName}>
              {ask.name}
            </Text>
          ) : null}
        </View>
      </SheetHead>
      <View style={wide ? styles.confirmButtonsWide : styles.confirmButtons}>
        <Pressable
          testID={`${testID}-no`}
          accessibilityRole="button"
          onPress={() => sheet.leave(id, onClose)}
          style={wide ? styles.confirmNoWide : styles.confirmNo}
        >
          <Text style={styles.confirmNoText}>{ask.no ?? words.cancel}</Text>
        </Pressable>
        <Pressable
          testID={`${testID}-yes`}
          accessibilityRole="button"
          onPress={agreed}
          style={wide ? styles.confirmYesWide : styles.confirmYes}
        >
          <Text
            style={wide ? styles.confirmYesTextWide : styles.confirmYesText}
          >
            {ask.yes}
          </Text>
        </Pressable>
      </View>
    </Sheet>
  );
}
