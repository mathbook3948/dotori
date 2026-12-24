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
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { Exchange } from "./Exchange";
import { ICON, sheets } from "./look";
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
        contentContainerStyle={styles.scroll}
        onScroll={scrolled}
        scrollEventThrottle={16}
        testID="greeting"
      >
        {children}
        <Animated.Text style={[styles.hello, again ? null : moving.hello]}>
          {words.hello}
        </Animated.Text>
        <Animated.View style={[styles.what, again ? null : moving.what]}>
          <Text style={styles.whatText}>{words.askAnything}</Text>
          <Text style={styles.whatText}>{words.onIt}</Text>
        </Animated.View>
        <View style={styles.talk}>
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
        </View>
      </ScrollView>
      <Animated.View style={[styles.foot, again ? null : moving.foot]}>
        <Pressable
          testID="start"
          accessibilityRole="button"
          onPress={start}
          style={styles.start}
        >
          <Text style={styles.startText}>{words.start}</Text>
          <Ionicons
            name="arrow-forward"
            size={ICON}
            color={palettes[scheme].canvas}
          />
        </Pressable>
      </Animated.View>
    </SafeAreaView>
  );
}
