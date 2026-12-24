import { Ionicons } from "@expo/vector-icons";
import { useRef, useState, type ComponentRef, type RefObject } from "react";
import { Image, Pressable, Text, TextInput, View } from "react-native";
import { camera, files, photos } from "../attach/pick";
import { seenWaiting } from "./pictures";
import type { Line } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { tap } from "../feel";
import { words } from "../words";
import { ICON, INPUT_ROWS, type Sheet } from "./look";
import { AttachMenu } from "./AttachMenu";
import { Glass } from "./Glass";
import { keptTogether } from "./keep";
import { quoteOf } from "./quote";
import type { Draft } from "./store";
import { QuoteText } from "./Said";
import { browser } from "../browser";
import { chat } from ".";

export function Composer({
  replying,
  drafts,
  tooLarge,
  ready,
  behind,
  styles,
  scheme,
}: {
  readonly replying: Line | null;
  readonly drafts: readonly Draft[];
  readonly tooLarge: boolean;
  readonly ready: boolean;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [draft, setDraft] = useState("");
  const [written, setWritten] = useState({ id: 0, focused: false });
  const input = useRef<ComponentRef<typeof TextInput>>(null);
  const palette = palettes[scheme];
  const off = !ready || (draft.trim() === "" && drafts.length === 0);

  async function pick(from: typeof photos) {
    chat.attach(await from());
  }

  function send() {
    if (chat.say(draft)) {
      browser.putOff();
      tap();
      setDraft("");
      const focused = input.current?.isFocused() ?? false;
      setWritten((was) => ({ id: was.id + 1, focused }));
    }
  }

  return (
    <View testID="composer-area" style={styles.composerArea}>
      <Glass
        styles={styles}
        scheme={scheme}
        shape="composer"
        interactive
        behind={behind}
      >
        <View style={[styles.composerInside, ready ? null : styles.waiting]}>
          {replying === null ? null : (
            <View testID="replying" style={styles.replying}>
              <View style={styles.replyingSaid}>
                <QuoteText
                  quote={quoteOf(replying)}
                  styles={styles}
                  scheme={scheme}
                />
              </View>
              <Pressable
                testID="reply-off"
                accessibilityRole="button"
                accessibilityLabel={words.replyOff}
                onPress={chat.stopReplying}
                style={styles.iconButton}
              >
                <Ionicons name="close" size={ICON} color={palette.muted} />
              </Pressable>
            </View>
          )}
          {drafts.length === 0 ? null : (
            <View testID="drafts" style={styles.drafts}>
              {drafts.map((picked) => (
                <DraftChip
                  key={picked.id}
                  picked={picked}
                  styles={styles}
                  scheme={scheme}
                  onLook={() => chat.look(seenWaiting(drafts), picked.id)}
                />
              ))}
            </View>
          )}
          {tooLarge ? (
            <Text testID="too-large" style={styles.composerNote}>
              {words.tooLarge}
            </Text>
          ) : null}
          <View style={styles.typing}>
            <AttachMenu
              choices={{
                photos: () => void pick(photos),
                camera: () => void pick(camera),
                files: () => void pick(files),
              }}
              styles={styles}
              scheme={scheme}
            />
            <TextInput
              key={written.id}
              testID="composer"
              ref={input}
              autoFocus={written.focused}
              style={styles.input}
              value={draft}
              onChangeText={setDraft}
              placeholder={words.message}
              placeholderTextColor={palette.muted}
              multiline
              rows={INPUT_ROWS}
            />
            <Pressable
              testID="send"
              accessibilityRole="button"
              accessibilityLabel={words.send}
              accessibilityState={{ disabled: off }}
              disabled={off}
              onPress={send}
              style={off ? styles.sendOff : styles.send}
            >
              <Ionicons
                name="arrow-up"
                size={ICON}
                color={off ? palette.muted : palette.canvas}
              />
            </Pressable>
          </View>
        </View>
      </Glass>
    </View>
  );
}

function DraftChip({
  picked,
  styles,
  scheme,
  onLook,
}: {
  readonly picked: Draft;
  readonly onLook: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View testID="draft" style={styles.draft}>
      {picked.image ? (
        <Pressable
          testID="draft-picture"
          accessibilityRole="imagebutton"
          accessibilityLabel={picked.name}
          onPress={onLook}
        >
          <Image source={{ uri: picked.uri }} style={styles.draftPicture} />
        </Pressable>
      ) : (
        <Ionicons
          name="document-outline"
          size={ICON}
          color={palettes[scheme].muted}
        />
      )}
      <Text numberOfLines={1} style={styles.draftName}>
        {keptTogether(picked.name)}
      </Text>
      <Pressable
        testID="take-off"
        accessibilityRole="button"
        accessibilityLabel={words.takeOff}
        onPress={() => chat.detach(picked.id)}
        style={styles.takeOff}
      >
        <Ionicons name="close" size={ICON} color={palettes[scheme].muted} />
      </Pressable>
    </View>
  );
}
