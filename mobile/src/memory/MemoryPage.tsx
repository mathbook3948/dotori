import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { tick } from "../feel";
import type { MemoryList, MemoryPart } from "../link/link";
import { CHEVRON, PAGE_ICON } from "../page/look";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { Fact } from "./Fact";
import { partIcon } from "./icons";
import { MEMORY_PART } from "./where";
import { memory } from ".";
import { nothingKept } from "./store";

export function MemoryPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { query, list } = useSyncExternalStore(
    memory.subscribe,
    memory.snapshot,
  );
  return (
    <SafeAreaView
      testID="memory"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.memory} />
      <Arrived
        value={list}
        render={(arrived) => (
          <Listed
            query={query}
            list={arrived}
            styles={styles}
            scheme={scheme}
          />
        )}
      />
    </SafeAreaView>
  );
}

function Search({
  query,
  styles,
  scheme,
}: {
  readonly query: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  return (
    <View style={styles.memorySearch}>
      <Ionicons name="search" size={ICON_SMALL} color={palette.muted} />
      <TextInput
        testID="memory-search"
        value={query}
        onChangeText={memory.search}
        placeholder={words.searchMemory}
        placeholderTextColor={palette.muted}
        returnKeyType="search"
        autoCorrect={false}
        style={styles.input}
      />
      {query === "" ? null : (
        <Pressable
          testID="memory-search-clear"
          accessibilityRole="button"
          accessibilityLabel={words.cancel}
          onPress={() => memory.search("")}
          style={styles.takeOff}
        >
          <Ionicons
            name="close-circle"
            size={ICON_SMALL}
            color={palette.muted}
          />
        </Pressable>
      )}
    </View>
  );
}

function Listed({
  query,
  list,
  styles,
  scheme,
}: {
  readonly query: string;
  readonly list: MemoryList;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (nothingKept(list)) {
    return (
      <EmptyPart
        testID="memory-empty"
        icon="document-text-outline"
        title={list.empty.title}
        hint={list.empty.hint}
      >
        <Failed failed={list.failed} styles={styles} />
      </EmptyPart>
    );
  }
  const parted = list.query === "" && list.parts.length > 0;
  return (
    <View style={styles.listPage}>
      <Search query={query} styles={styles} scheme={scheme} />
      {list.facts.length === 0 ? (
        <Text testID="memory-missed" style={styles.memorySaid}>
          {keptTogether(list.empty.title)}
        </Text>
      ) : parted ? (
        <FlatList
          data={list.parts}
          keyExtractor={(part) => part.id}
          renderItem={({ item }) => (
            <Part part={item} styles={styles} scheme={scheme} />
          )}
          ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          style={styles.memoryCard}
        />
      ) : (
        <FlatList
          data={list.facts}
          keyExtractor={(row) => row.id}
          renderItem={({ item }) => <Fact row={item} styles={styles} />}
          ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          style={styles.memoryCard}
        />
      )}
      {list.failed === null ? null : (
        <View style={styles.pageFoot}>
          <Failed failed={list.failed} styles={styles} />
        </View>
      )}
    </View>
  );
}

function Part({
  part,
  styles,
  scheme,
}: {
  readonly part: MemoryPart;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];

  function opened() {
    tick();
    router.navigate({ pathname: MEMORY_PART, params: { id: part.id } });
  }

  return (
    <Pressable
      testID={`memory-part-${part.id}`}
      accessibilityRole="button"
      onPress={opened}
      style={styles.memoryPart}
    >
      <Ionicons
        name={partIcon(part.id)}
        size={PAGE_ICON}
        color={palette.muted}
      />
      <View style={styles.memoryPartNamed}>
        <Text style={styles.memoryText}>{part.name}</Text>
        {part.about === "" ? null : (
          <Text numberOfLines={1} style={styles.memoryDay}>
            {part.about}
          </Text>
        )}
      </View>
      {part.count === null ? null : (
        <Text style={styles.memoryCount}>{part.count}</Text>
      )}
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}

function Failed({
  failed,
  styles,
}: {
  readonly failed: string | null;
  readonly styles: Sheet;
}) {
  return failed === null ? null : (
    <View testID="memory-failed" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(failed)}</Text>
    </View>
  );
}
