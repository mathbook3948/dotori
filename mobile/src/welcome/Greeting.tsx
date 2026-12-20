import { Ionicons } from "@expo/vector-icons";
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
import { Character } from "../character/Character";
import { tap } from "../feel";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { Exchange } from "./Exchange";
import { Flying, type Seen } from "./Flying";
import { face, FACE, ICON, moving, sheets, talks } from "./look";

export function Greeting({
  seen,
  onScroll,
  onStart,
}: {
  readonly seen: Seen;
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
        <Animated.View style={seen.from === null ? moving.face : null}>
          <Flying seen={seen}>
            <Character
              side={FACE}
              ground={palettes[scheme].canvas}
              scheme={scheme}
              moving={face}
            />
          </Flying>
        </Animated.View>
        <Animated.Text style={[styles.hello, moving.hello]}>
          {words.hello}
        </Animated.Text>
        <Animated.View style={[styles.what, moving.what]}>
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
          />
          <Exchange
            ask={words.webAsk}
            reply={words.webReply}
            icon="globe-outline"
            styles={styles}
            moving={talks[1]}
          />
          <Exchange
            ask={words.pcAsk}
            reply={words.pcReply}
            icon="folder-outline"
            styles={styles}
            moving={talks[2]}
          />
        </View>
      </ScrollView>
      <Animated.View style={[styles.foot, moving.foot]}>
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
