import { useState } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { keptTogether } from "../chat/keep";
import type { Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { filled, words } from "../words";
import type { SiteLogin as Asked } from "./screen";
import { browser } from ".";

export function SiteLogin({
  login,
  styles,
}: {
  readonly login: Asked;
  readonly styles: Sheet;
}) {
  const [name, setName] = useState("");
  const [secret, setSecret] = useState("");

  function answer(go: boolean) {
    tick();
    browser.logIn(login.id, go ? { name, secret } : null);
  }

  return (
    <Animated.View
      testID="site-login"
      style={[styles.askOpen, moving.entering]}
    >
      <Text style={styles.formTitle}>
        {keptTogether(filled(words.logInTo, { site: login.site }))}
      </Text>
      <View style={styles.askRow}>
        <Text style={styles.askLabel}>{words.loginName}</Text>
        <TextInput
          testID="login-name"
          value={name}
          onChangeText={setName}
          autoCapitalize="none"
          autoCorrect={false}
          textContentType="username"
          style={styles.loginInput}
        />
      </View>
      <View style={styles.askRow}>
        <Text style={styles.askLabel}>{words.loginSecret}</Text>
        <TextInput
          testID="login-secret"
          value={secret}
          onChangeText={setSecret}
          secureTextEntry
          autoCapitalize="none"
          autoCorrect={false}
          textContentType="password"
          onSubmitEditing={() => answer(true)}
          style={styles.loginInput}
        />
      </View>
      {login.again ? (
        <Text style={styles.wrong}>{keptTogether(words.loginWrong)}</Text>
      ) : null}
      <Text style={styles.askNote}>{keptTogether(words.loginKept)}</Text>
      <View style={styles.askButtons}>
        <Pressable
          testID="login-cancel"
          accessibilityRole="button"
          onPress={() => answer(false)}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{words.cancel}</Text>
        </Pressable>
        <Pressable
          testID="login-go"
          accessibilityRole="button"
          onPress={() => answer(true)}
          style={styles.allowButton}
        >
          <Text style={styles.allowText}>{words.logIn}</Text>
        </Pressable>
      </View>
    </Animated.View>
  );
}
