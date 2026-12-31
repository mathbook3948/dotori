import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { ICON, sheets } from "../chat/look";
import { tick } from "../feel";
import { Sheet, SheetHead } from "../page/Sheet";
import { sheet } from "../page/store";
import { palettes, useScheme } from "../theme";
import { words } from "../words";

export function HowTo({ onClose }: { readonly onClose: () => void }) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  const id = useId();
  return (
    <Sheet id={id} testID="browser-how-to-sheet" roomy onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.browserHowToHead}>
          <Text accessibilityRole="header" style={styles.browserHowToTitle}>
            {words.howTo}
          </Text>
          <Pressable
            testID="browser-how-to-close"
            accessibilityRole="button"
            accessibilityLabel={words.close}
            onPress={() => {
              tick();
              sheet.leave(id, onClose);
            }}
            style={styles.iconButton}
          >
            <Ionicons name="close" size={ICON} color={palette.muted} />
          </Pressable>
        </View>
      </SheetHead>
      <FlatList
        style={styles.browserHowToList}
        contentContainerStyle={styles.browserHowToSteps}
        data={words.howToSteps}
        keyExtractor={(step) => step.id}
        renderItem={({ item }) => (
          <View style={styles.browserHowToStep}>
            <Text style={styles.browserHowToName}>{item.title}</Text>
            <Text style={styles.browserHowToBody}>{item.body}</Text>
          </View>
        )}
        ItemSeparatorComponent={() => <View style={styles.browserHowToGap} />}
      />
    </Sheet>
  );
}
