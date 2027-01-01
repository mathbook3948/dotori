import {
  useImperativeHandle,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type Ref,
  type RefObject,
} from "react";
import {
  Image,
  Pressable,
  Text,
  TextInput,
  View,
  type TextInputKeyPressEvent,
} from "react-native";
import { Icon } from "../page/Icon";
import { camera, files, photos } from "../attach/pick";
import { seenWaiting } from "./pictures";
import type { Line } from "../link/link";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { tap } from "../feel";
import { typing } from "../typing";
import { words } from "../words";
import { ICON, INPUT_ROWS, type Sheet } from "./look";
import { AttachMenu } from "./AttachMenu";
import { sends } from "./enter";
import { Glass } from "./Glass";
import { keptTogether } from "./keep";
import { quoteOf } from "./quote";
import type { Draft } from "./store";
import { QuoteText } from "./Said";
import { browser } from "../browser";
import { find } from "../find";
import { kindOf } from "../attach/names";
import { useHover } from "../page/hover";
import { FileCard } from "./FileCard";
import { TAKE_OFF_ICON } from "./fileParts";
import { chat } from ".";

const UP = "↑";

export type ComposerHandle = { readonly type: () => void };

export function Composer({
  ref,
  replying,
  drafts,
  tooLarge,
  ready,
  behind,
  styles,
  scheme,
}: {
  readonly ref: Ref<ComposerHandle>;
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
  const wide = useWide();
  const input = useRef<ComponentRef<typeof TextInput>>(null);
  const palette = palettes[scheme];
  const off = !ready || (draft.trim() === "" && drafts.length === 0);

  useSyncExternalStore(typing.subscribe, typing.snapshot);
  useImperativeHandle(ref, () => ({ type: () => input.current?.focus() }));

  async function pick(from: typeof photos) {
    chat.attach(await from());
  }

  function send() {
    if (chat.say(draft)) {
      find.leave();
      browser.putOff();
      tap();
      setDraft("");
      const focused = input.current?.isFocused() ?? false;
      setWritten((was) => ({ id: was.id + 1, focused }));
    }
  }

  function pressed(event: TextInputKeyPressEvent) {
    if (!sends(event)) {
      return;
    }
    event.preventDefault();
    if (!off) {
      send();
    }
  }

  return (
    <View
      testID="composer-area"
      style={wide ? styles.composerAreaWide : styles.composerArea}
    >
      <Glass
        styles={styles}
        scheme={scheme}
        shape="composer"
        interactive
        behind={behind}
      >
        <View style={[styles.composerInside, ready ? null : styles.waiting]}>
          {replying === null ? null : (
            <Replying to={replying} styles={styles} scheme={scheme} />
          )}
          {drafts.length === 0 ? null : (
            <Drafts drafts={drafts} styles={styles} scheme={scheme} />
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
              autoFocus={written.focused || (wide && POINTED)}
              style={styles.input}
              value={draft}
              onChangeText={setDraft}
              onKeyPress={pressed}
              placeholder={words.message}
              placeholderTextColor={palette.muted}
              multiline
              rows={INPUT_ROWS}
            />
            <Send off={off} styles={styles} scheme={scheme} onPress={send} />
          </View>
        </View>
      </Glass>
    </View>
  );
}

function Replying({
  to,
  styles,
  scheme,
}: {
  readonly to: Line;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View testID="replying" style={styles.replying}>
      <View style={styles.replyingSaid}>
        <QuoteText quote={quoteOf(to)} styles={styles} scheme={scheme} />
      </View>
      <Pressable
        testID="reply-off"
        accessibilityRole="button"
        accessibilityLabel={words.replyOff}
        onPress={chat.stopReplying}
        style={styles.iconButton}
      >
        <Icon name="close" size={ICON} color={palettes[scheme].muted} />
      </Pressable>
    </View>
  );
}

function Send({
  off,
  styles,
  scheme,
  onPress,
}: {
  readonly off: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onPress: () => void;
}) {
  const palette = palettes[scheme];
  const wide = useWide();
  return (
    <Pressable
      testID="send"
      accessibilityRole="button"
      accessibilityLabel={words.send}
      accessibilityState={{ disabled: off }}
      disabled={off}
      onPress={onPress}
      style={off ? styles.sendOff : styles.send}
    >
      {wide ? (
        <Text style={off ? styles.sendTextOff : styles.sendText}>{UP}</Text>
      ) : (
        <Icon
          name="arrow-up"
          size={ICON}
          color={off ? palette.muted : palette.canvas}
        />
      )}
    </Pressable>
  );
}

function Drafts({
  drafts,
  styles,
  scheme,
}: {
  readonly drafts: readonly Draft[];
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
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
  const wide = useWide();
  if (wide) {
    return (
      <WideDraft
        picked={picked}
        styles={styles}
        scheme={scheme}
        onLook={onLook}
      />
    );
  }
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
        <Icon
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
        <Icon name="close" size={ICON} color={palettes[scheme].muted} />
      </Pressable>
    </View>
  );
}

function WideDraft({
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
  const { hovered, enter, leave } = useHover();
  return (
    <View testID="draft" onPointerEnter={enter} onPointerLeave={leave}>
      {picked.image ? (
        <Pressable
          testID="draft-picture"
          accessibilityRole="imagebutton"
          accessibilityLabel={picked.name}
          onPress={onLook}
        >
          <Image source={{ uri: picked.uri }} style={styles.draftWide} />
        </Pressable>
      ) : (
        <FileCard
          name={picked.name}
          kind={kindOf(picked.name)}
          styles={styles}
          scheme={scheme}
        />
      )}
      <Pressable
        testID="take-off"
        accessibilityRole="button"
        accessibilityLabel={words.takeOff}
        onPress={() => chat.detach(picked.id)}
        style={hovered ? styles.takeOffWide : styles.takeOffAway}
      >
        <Icon
          name="close"
          size={TAKE_OFF_ICON}
          wideSize={TAKE_OFF_ICON}
          color={palettes[scheme].canvas}
        />
      </Pressable>
    </View>
  );
}
