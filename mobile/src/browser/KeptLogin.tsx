import { useState, useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { CardButton } from "../chat/CardButton";
import { keptTogether } from "../chat/keep";
import { ICON, type Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { Icon } from "../page/Icon";
import { persona } from "../persona";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { filled, words } from "../words";
import type { LogInCard } from "./screen";
import { Tick } from "./Tick";
import { browser } from ".";

type Choice = { readonly id: string; readonly label: string };

export function KeptLogin({
  card,
  styles,
  scheme,
}: {
  readonly card: LogInCard;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const [chosen, setChosen] = useState(0);
  const [trust, setTrust] = useState(false);
  const wide = useWide();
  const several = card.accounts.length > 1;
  const choices: readonly Choice[] = card.accounts.map((account) => ({
    id: account.id,
    label: filled(words.logInAccount, {
      host: card.host,
      site: card.site,
      id: account.name ?? words.withoutId,
    }),
  }));

  function answer(allow: boolean) {
    tick();
    browser.allow(card.id, allow, trust, chosen);
  }

  return (
    <Animated.View
      testID="kept-login"
      style={[styles.askOpen, moving.entering]}
    >
      <View style={styles.failedHead}>
        <Icon
          name="lock-closed-outline"
          size={ICON}
          color={palettes[scheme].text}
        />
        <Text style={styles.formTitle}>
          {keptTogether(
            filled(words.logInWithKept, { host: card.host, site: card.site }),
          )}
        </Text>
      </View>
      <View style={styles.accounts}>
        <Text style={styles.askLabel}>
          {several ? words.chooseAccount : words.account}
        </Text>
        {choices.map((choice) => (
          <Account
            key={choice.id}
            choice={choice}
            on={choice.id === String(chosen)}
            several={several}
            onPress={() => setChosen(Number(choice.id))}
            styles={styles}
          />
        ))}
      </View>
      <Text style={styles.askNote}>
        {keptTogether(
          filled(words.logInNote, {
            name: look.name,
            host: card.host,
            path: card.path,
          }),
        )}
      </Text>
      <View style={styles.keptFoot}>
        <View style={wide ? styles.askSpace : null}>
          <Tick
            testID="card-trust"
            label={words.stopAsking}
            on={trust}
            muted
            onPress={() => setTrust(!trust)}
            styles={styles}
            scheme={scheme}
          />
        </View>
        <View style={styles.askButtons}>
          <CardButton
            testID="card-decline"
            label={words.decline}
            look="other"
            styles={styles}
            onPress={() => answer(false)}
          />
          <CardButton
            testID="card-allow"
            label={words.logIn}
            look="main"
            styles={styles}
            onPress={() => answer(true)}
          />
        </View>
      </View>
    </Animated.View>
  );
}

function Account({
  choice,
  on,
  several,
  onPress,
  styles,
}: {
  readonly choice: Choice;
  readonly on: boolean;
  readonly several: boolean;
  readonly onPress: () => void;
  readonly styles: Sheet;
}) {
  if (!several) {
    return <Text style={styles.tickText}>{keptTogether(choice.label)}</Text>;
  }
  return (
    <Pressable
      testID={`card-account-${choice.id}`}
      role="radio"
      aria-checked={on}
      onPress={onPress}
      style={styles.tickRow}
    >
      <View style={on ? styles.radioOn : styles.radioOff} />
      <Text style={styles.tickText}>{keptTogether(choice.label)}</Text>
    </Pressable>
  );
}
