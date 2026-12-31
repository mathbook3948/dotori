import { Ionicons } from "@expo/vector-icons";
import type { ReactNode } from "react";
import {
  Pressable,
  ScrollView,
  Text,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { tap } from "../feel";
import { useWide } from "../room";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { Exchange } from "./Exchange";
import { ICON, sheets, type Sheet } from "./look";
import { moving, talks } from "./motion";

export function Greeting({
  children,
  again,
  onScroll,
  onStart,
}: {
  readonly children: ReactNode;
  readonly again: boolean;
  readonly onScroll: (by: number) => void;
  readonly onStart: () => void;
}) {
  const wide = useWide();
  const scheme = useScheme();
  const styles = sheets[scheme];

  function scrolled(event: NativeSyntheticEvent<NativeScrollEvent>) {
    onScroll(event.nativeEvent.contentOffset.y);
  }

  function start() {
    tap();
    onStart();
  }

  return (
    <SafeAreaView testID="screen" style={styles.screen}>
      <ScrollView
        style={styles.page}
        contentContainerStyle={wide ? styles.beside : styles.scroll}
        onScroll={scrolled}
        scrollEventThrottle={16}
        testID="greeting"
      >
        <View style={wide ? styles.greetedBeside : null}>
          {children}
          <Animated.Text style={[styles.hello, again ? null : moving.hello]}>
            {words.hello}
          </Animated.Text>
          <Animated.View style={[styles.what, again ? null : moving.what]}>
            <Text style={styles.whatText}>{words.askAnything}</Text>
            <Text style={styles.whatText}>{words.onIt}</Text>
          </Animated.View>
          {wide ? <Start again={again} wide onPress={start} /> : null}
        </View>
        <View style={wide ? styles.talkBeside : styles.talk}>
          <Talk again={again} styles={styles} />
        </View>
      </ScrollView>
      {wide ? null : <Start again={again} wide={false} onPress={start} />}
    </SafeAreaView>
  );
}

function Start({
  again,
  wide,
  onPress,
}: {
  readonly again: boolean;
  readonly wide: boolean;
  readonly onPress: () => void;
}) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  return (
    <Animated.View
      style={[
        wide ? styles.footBeside : styles.foot,
        again ? null : moving.foot,
      ]}
    >
      <Pressable
        testID="start"
        accessibilityRole="button"
        onPress={onPress}
        style={wide ? styles.startBeside : styles.start}
      >
        <Text style={styles.startText}>{words.start}</Text>
        <Ionicons
          name="arrow-forward"
          size={ICON}
          color={palettes[scheme].canvas}
        />
      </Pressable>
    </Animated.View>
  );
}

function Talk({
  again,
  styles,
}: {
  readonly again: boolean;
  readonly styles: Sheet;
}) {
  return (
    <>
      <Exchange
        ask={words.scheduleAsk}
        reply={words.scheduleReply}
        icon="alarm-outline"
        styles={styles}
        moving={talks[0]}
        still={again}
      />
      <Exchange
        ask={words.webAsk}
        reply={words.webReply}
        icon="globe-outline"
        styles={styles}
        moving={talks[1]}
        still={again}
      />
      <Exchange
        ask={words.pcAsk}
        reply={words.pcReply}
        icon="folder-outline"
        styles={styles}
        moving={talks[2]}
        still={again}
      />
    </>
  );
}
