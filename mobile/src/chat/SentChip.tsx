import { useSyncExternalStore } from "react";
import { Image, Pressable, Text, View } from "react-native";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { isImage, kindOf } from "../attach/names";
import type { SentFile, Speaker } from "../link/link";
import { sent } from "../sent";
import type { Got } from "../sent/store";
import { SAVES, open, save, share } from "../sent/hand";
import { palettes, placed, size, type Scheme } from "../theme";
import { filled, words } from "../words";
import { SHARE_ICON } from "./acts";
import { ICON, type Sheet } from "./look";
import { shownWidth, seenAmong } from "./pictures";
import { chat } from ".";

export function SentFiles({
  files,
  speaker,
  pictures,
  styles,
  scheme,
}: {
  readonly files: readonly SentFile[];
  readonly speaker: Speaker;
  readonly pictures: ReadonlyMap<string, string>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { uris } = useSyncExternalStore(sent.subscribe, sent.snapshot);
  const all = new Map([...uris, ...pictures]);
  return (
    <View
      style={[
        styles.sentFiles,
        speaker === "owner" ? styles.sentFilesOwner : null,
      ]}
    >
      {files.map((file) => (
        <SentChip
          key={file.id}
          file={file}
          picture={isImage(file.name) ? (all.get(file.id) ?? null) : null}
          large={speaker !== "owner"}
          onLook={() => chat.look(seenAmong(files, all), file.id)}
          styles={styles}
          scheme={scheme}
        />
      ))}
    </View>
  );
}

function SentChip({
  file,
  picture,
  large,
  styles,
  scheme,
  onLook,
}: {
  readonly file: SentFile;
  readonly picture: string | null;
  readonly large: boolean;
  readonly onLook: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { coming, ratios } = useSyncExternalStore(
    sent.subscribe,
    sent.snapshot,
  );
  if (picture !== null || (isImage(file.name) && coming.has(file.id))) {
    return (
      <SentPicture
        name={file.name}
        picture={picture}
        ratio={ratios.get(file.id) ?? 1}
        large={large}
        styles={styles}
        onLook={onLook}
      />
    );
  }
  return <SentFileCard file={file} styles={styles} scheme={scheme} />;
}

function SentPicture({
  name,
  picture,
  ratio,
  large,
  styles,
  onLook,
}: {
  readonly name: string;
  readonly ratio: number;
  readonly picture: string | null;
  readonly large: boolean;
  readonly styles: Sheet;
  readonly onLook: () => void;
}) {
  const wide = { width: shownWidth(ratio), height: size["attachment-sent"] };
  if (picture === null) {
    return (
      <View
        testID="sent-coming"
        accessibilityLabel={name}
        style={[
          large ? styles.sentLarge : styles.sentPicture,
          large ? placed(wide) : null,
          styles.sentComing,
        ]}
      />
    );
  }
  return (
    <Pressable
      testID="sent-picture"
      accessibilityRole="imagebutton"
      accessibilityLabel={name}
      onPress={onLook}
      style={styles.sentRoom}
    >
      <Image
        source={{ uri: picture }}
        style={[
          large ? styles.sentLarge : styles.sentPicture,
          large ? placed(wide) : null,
        ]}
      />
    </Pressable>
  );
}

function stateOf(file: SentFile, { coming, away }: Got): string {
  const part = coming.get(file.id);
  if (part !== undefined) {
    return filled(words.fileComing, {
      percent: String(Math.floor(part * 100)),
    });
  }
  return away.has(file.id) ? words.fileAway : kindOf(file.name);
}

function SentFileCard({
  file,
  styles,
  scheme,
}: {
  readonly file: SentFile;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const got = useSyncExternalStore(sent.subscribe, sent.snapshot);
  const image = isImage(file.name);
  return (
    <View style={styles.sentFile}>
      <Pressable
        testID="sent-file"
        accessibilityRole="button"
        accessibilityLabel={file.name}
        style={styles.sentFileOpen}
        onPress={() => {
          sent.take(file, (uri) => {
            if (!image) {
              void open(uri);
            }
          });
        }}
      >
        <Icon
          name={image ? "image-outline" : "document-outline"}
          size={ICON}
          color={palettes[scheme].muted}
        />
        <View style={styles.sentFileSaid}>
          <Text numberOfLines={1} style={styles.sentFileName}>
            {file.name}
          </Text>
          <Text style={styles.sentFileKind}>{stateOf(file, got)}</Text>
        </View>
      </Pressable>
      {SAVES ? (
        <HandButton
          testID="sent-save"
          label={words.saveFile}
          icon="download-outline"
          styles={styles}
          scheme={scheme}
          onPress={() => sent.take(file, (uri) => void save(uri))}
        />
      ) : null}
      <HandButton
        testID="sent-share"
        label={words.share}
        icon={SHARE_ICON}
        styles={styles}
        scheme={scheme}
        onPress={() => sent.take(file, (uri) => void share(uri))}
      />
    </View>
  );
}

function HandButton({
  testID,
  label,
  icon,
  styles,
  scheme,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly icon: Glyph;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onPress: () => void;
}) {
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      style={styles.sentHand}
      onPress={onPress}
    >
      <Icon name={icon} size={ICON} color={palettes[scheme].muted} />
    </Pressable>
  );
}
