import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON, ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { tick } from "../feel";
import type { FactRow, MemoryList } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { FACT } from "./where";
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
      <View style={styles.pageEmpty}>
        <Ionicons
          name="document-text-outline"
          size={ICON * 1.6}
          color={palettes[scheme].muted}
        />
        <Text testID="memory-empty" style={styles.pageEmptyTitle}>
          {keptTogether(list.empty.title)}
        </Text>
        {list.empty.hint === "" ? null : (
          <Text style={styles.pageEmptyHint}>
            {keptTogether(list.empty.hint)}
          </Text>
        )}
        <Failed failed={list.failed} styles={styles} />
      </View>
    );
  }
  const missed = list.facts.length === 0;
  return (
    <View style={styles.memoryPage}>
      <Search query={query} styles={styles} scheme={scheme} />
      <Text testID="memory-overview" style={styles.memorySaid}>
        {keptTogether(missed ? list.empty.title : list.overview)}
      </Text>
      {missed ? null : (
        <FlatList
          data={list.facts}
          keyExtractor={(row) => row.id}
          renderItem={({ item }) => <Fact row={item} styles={styles} />}
          ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          style={styles.pageCard}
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

function Fact({
  row,
  styles,
}: {
  readonly row: FactRow;
  readonly styles: Sheet;
}) {
  const router = useRouter();

  function opened() {
    tick();
    memory.open(row.id);
    router.navigate({ pathname: FACT, params: { id: row.id } });
  }

  return (
    <Pressable
      testID={`fact-${row.id}`}
      accessibilityRole="button"
      onPress={opened}
      style={styles.memoryRow}
    >
      <Text numberOfLines={3} style={styles.memoryText}>
        {keptTogether(row.text)}
      </Text>
      <Text style={styles.memoryDay}>{row.learned}</Text>
    </Pressable>
  );
}
