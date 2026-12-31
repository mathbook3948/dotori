import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { Sheet, SheetHead } from "../page/Sheet";
import { sheet } from "../page/store";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { keptTogether } from "./keep";
import { ICON, type Sheet as Look } from "./look";
import { partsOf } from "./long";
import type { Unfolded } from "./store";
import { chat } from ".";

export function LongSheet({
  unfolded,
  styles,
  scheme,
}: {
  readonly unfolded: Unfolded;
  readonly styles: Look;
  readonly scheme: Scheme;
}) {
  const id = useId();
  const { title, text, code } = unfolded;
  return (
    <Sheet id={id} testID="long-sheet" roomy onClose={chat.fold}>
      <SheetHead id={id}>
        <View style={styles.longHead}>
          <Text style={styles.longTitle}>{keptTogether(title)}</Text>
          <Pressable
            testID="long-close"
            accessibilityRole="button"
            accessibilityLabel={words.jobClose}
            onPress={() => sheet.leave(id, chat.fold)}
            style={styles.iconButton}
          >
            <Ionicons name="close" size={ICON} color={palettes[scheme].muted} />
          </Pressable>
        </View>
      </SheetHead>
      <FlatList
        testID="long-list"
        style={styles.jobSheetList}
        contentContainerStyle={styles.jobSheetBody}
        data={partsOf(text)}
        keyExtractor={(part) => part.id}
        initialNumToRender={2}
        windowSize={5}
        renderItem={({ item }) => (
          <Text selectable style={code ? styles.askCode : styles.askValue}>
            {item.text}
          </Text>
        )}
      />
    </Sheet>
  );
}
