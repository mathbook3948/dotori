import { Ionicons } from "@expo/vector-icons";
import { useLocalSearchParams } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import type { MemoryPart, MemorySection } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyCard } from "../page/Empty";
import { useHeadRoom, useListEnd } from "../page/end";
import { palettes, placed, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { Fact } from "./Fact";
import { headingIcon } from "./icons";
import { partOf } from "./store";
import { memory } from ".";

export function PartPage() {
  const { id = "" } = useLocalSearchParams<{ id?: string }>();
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { list } = useSyncExternalStore(memory.subscribe, memory.snapshot);
  const part = list === null ? null : partOf(list, id);
  return (
    <SafeAreaView testID="memory-part" edges={["top"]} style={styles.screen}>
      <PageHead title={part?.name ?? words.memory} />
      {list !== null && part === null ? (
        <EmptyCard testID="memory-part-gone" said={words.partGone} />
      ) : (
        <Arrived
          value={part}
          render={(arrived) => (
            <Sections part={arrived} styles={styles} scheme={scheme} />
          )}
        />
      )}
    </SafeAreaView>
  );
}

function Sections({
  part,
  styles,
  scheme,
}: {
  readonly part: MemoryPart;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
  return (
    <FlatList
      data={part.sections}
      keyExtractor={(section) => section.id}
      renderItem={({ item }) => (
        <Section section={item} styles={styles} scheme={scheme} />
      )}
      ItemSeparatorComponent={() => <View style={styles.memoryGap} />}
      style={placed({ marginTop: lift })}
      contentContainerStyle={[
        styles.pageList,
        placed({ paddingTop: room, paddingBottom: end }),
      ]}
    />
  );
}

function Section({
  section,
  styles,
  scheme,
}: {
  readonly section: MemorySection;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const icon = headingIcon(section.kind);
  return (
    <View testID={`memory-section-${section.id}`} style={styles.memorySection}>
      {section.name === "" ? null : (
        <View style={styles.memoryHeading}>
          {icon === null ? null : (
            <Ionicons
              name={icon}
              size={ICON_SMALL}
              color={palettes[scheme].muted}
            />
          )}
          <Text
            accessibilityRole="header"
            numberOfLines={1}
            style={icon === null ? styles.memoryDayName : styles.memoryName}
          >
            {section.name}
          </Text>
          {section.caption === "" ? null : (
            <Text numberOfLines={1} style={styles.memoryCaption}>
              {section.caption}
            </Text>
          )}
        </View>
      )}
      {section.facts.map((row) => (
        <Fact key={row.id} row={row} styles={styles} />
      ))}
    </View>
  );
}
