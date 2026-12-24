import { Ionicons } from "@expo/vector-icons";
import { useLocalSearchParams, useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { GlassButton } from "../chat/GlassButton";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { EmptyCard } from "../page/Empty";
import { useListEnd, useHeadRoom } from "../page/end";
import { lift, tick } from "../feel";
import type { Around, FactPage, Heard } from "../link/link";
import { palettes, placed, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { FACT } from "./where";
import { memory } from ".";

export function FactView() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { id = "" } = useLocalSearchParams<{ id?: string }>();
  const { facts } = useSyncExternalStore(memory.subscribe, memory.snapshot);
  const [asking, setAsking] = useState(false);
  const shown = facts[id] ?? null;
  const page = shown?.page ?? null;

  function ask() {
    lift();
    setAsking(true);
  }

  return (
    <SafeAreaView testID="fact-page" edges={["top"]} style={styles.screen}>
      <PageHead title={words.memory}>
        {page === null ? null : (
          <GlassButton
            testID="fact-forget"
            label={words.forgetFact}
            icon="trash-outline"
            scheme={scheme}
            onPress={ask}
          />
        )}
      </PageHead>
      {asking && page !== null ? (
        <Forgetting
          page={page}
          onKeep={() => setAsking(false)}
          styles={styles}
        />
      ) : null}
      {shown?.gone === true ? (
        <EmptyCard testID="fact-gone" said={words.factGone} />
      ) : (
        <Arrived
          value={page}
          render={(arrived) => (
            <Opened
              page={arrived}
              flat={asking}
              styles={styles}
              scheme={scheme}
            />
          )}
        />
      )}
    </SafeAreaView>
  );
}

function Opened({
  page,
  flat,
  styles,
  scheme,
}: {
  readonly page: FactPage;
  readonly flat: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const end = useListEnd();
  const { room, lift } = useHeadRoom(!flat);
  return (
    <FlatList
      data={page.around}
      keyExtractor={(around) => around.id}
      renderItem={({ item }) => (
        <AroundRow
          page={page.id}
          around={item}
          styles={styles}
          scheme={scheme}
        />
      )}
      ItemSeparatorComponent={() => <View style={styles.factGap} />}
      ListHeaderComponent={<Head page={page} styles={styles} />}
      style={placed({ marginTop: lift })}
      contentContainerStyle={[
        styles.skillPage,
        placed({ paddingTop: room, paddingBottom: end }),
      ]}
    />
  );
}

function Head({
  page,
  styles,
}: {
  readonly page: FactPage;
  readonly styles: Sheet;
}) {
  return (
    <View>
      <View style={styles.factHead}>
        <Text testID="fact-text" selectable style={styles.factText}>
          {page.text}
        </Text>
        <Text style={styles.memoryDay}>{page.learned}</Text>
      </View>
      {page.heard.length === 0 ? null : (
        <View style={styles.factSection}>
          {page.heard.map((heard) => (
            <HeardRow key={heard.id} heard={heard} styles={styles} />
          ))}
        </View>
      )}
    </View>
  );
}

function HeardRow({
  heard,
  styles,
}: {
  readonly heard: Heard;
  readonly styles: Sheet;
}) {
  return (
    <View testID="fact-heard" style={styles.heard}>
      <Text style={styles.heardMark}>{words.openQuote}</Text>
      <View style={styles.heardMain}>
        <Text selectable style={styles.memoryText}>
          {heard.text}
        </Text>
        <View style={styles.heardSaid}>
          {heard.channel === null ? null : (
            <Text style={styles.memoryDay}>{heard.channel}</Text>
          )}
          <Text style={styles.memoryDay}>{heard.at}</Text>
        </View>
      </View>
    </View>
  );
}

function AroundRow({
  page,
  around,
  styles,
  scheme,
}: {
  readonly page: string;
  readonly around: Around;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const opens = around.opens;

  function opened() {
    if (opens === null) {
      return;
    }
    tick();
    memory.open(opens);
    router.navigate({ pathname: FACT, params: { id: opens } });
  }

  return opens === null ? (
    <View testID="fact-around" style={styles.around}>
      <AroundSaid around={around} styles={styles} />
      <TakeBack page={page} around={around} styles={styles} scheme={scheme} />
    </View>
  ) : (
    <Pressable
      testID={`fact-around-${opens}`}
      accessibilityRole="button"
      onPress={opened}
      style={styles.around}
    >
      <AroundSaid around={around} styles={styles} />
      <TakeBack page={page} around={around} styles={styles} scheme={scheme} />
      <Ionicons
        name="chevron-forward"
        size={ICON_SMALL}
        color={palettes[scheme].muted}
      />
    </Pressable>
  );
}

function TakeBack({
  page,
  around,
  styles,
  scheme,
}: {
  readonly page: string;
  readonly around: Around;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (around.undo === null) {
    return null;
  }
  const { fact, label } = around.undo;

  function took() {
    tick();
    memory.split(page, fact);
  }

  return (
    <Pressable
      testID={`fact-undo-${fact}`}
      accessibilityRole="button"
      accessibilityLabel={label}
      onPress={took}
      style={styles.takeBack}
    >
      <Ionicons
        name="arrow-undo-outline"
        size={ICON_SMALL + 2}
        color={palettes[scheme].muted}
      />
    </Pressable>
  );
}

function AroundSaid({
  around,
  styles,
}: {
  readonly around: Around;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.heardMain}>
      <Text style={styles.skillTitle}>{around.label}</Text>
      <Text style={styles.memoryText}>{keptTogether(around.text)}</Text>
      {around.when === "" ? null : (
        <Text style={styles.memoryDay}>{around.when}</Text>
      )}
    </View>
  );
}

function Forgetting({
  page,
  onKeep,
  styles,
}: {
  readonly page: FactPage;
  readonly onKeep: () => void;
  readonly styles: Sheet;
}) {
  const router = useRouter();

  function forgot() {
    tick();
    memory.forget(page.id);
    router.back();
  }

  return (
    <View testID="fact-forget-ask" style={styles.skillAsk}>
      <Text style={styles.askTitle}>{words.forgetFactAsk}</Text>
      <View style={styles.askButtons}>
        <Pressable
          testID="fact-forget-no"
          accessibilityRole="button"
          onPress={onKeep}
          style={styles.quietButton}
        >
          <Text style={styles.declineText}>{words.cancel}</Text>
        </Pressable>
        <Pressable
          testID="fact-forget-yes"
          accessibilityRole="button"
          onPress={forgot}
          style={styles.dangerButton}
        >
          <Text style={styles.dangerText}>{words.forgetFactYes}</Text>
        </Pressable>
      </View>
    </View>
  );
}
