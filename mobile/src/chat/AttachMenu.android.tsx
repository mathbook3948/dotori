import { Ionicons } from "@expo/vector-icons";
import {
  DropdownMenu,
  DropdownMenuItem,
  Host,
  RNHostView,
  Text,
} from "@expo/ui/jetpack-compose";
import { useState } from "react";
import { Pressable } from "react-native";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import type { Choices } from "./AttachMenu";
import { ICON, type Sheet } from "./look";

export function AttachMenu({
  choices,
  styles,
  scheme,
}: {
  readonly choices: Choices;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [open, setOpen] = useState(false);

  function chose(choice: () => void) {
    return () => {
      setOpen(false);
      choice();
    };
  }

  return (
    <Host matchContents>
      <DropdownMenu expanded={open} onDismissRequest={() => setOpen(false)}>
        <DropdownMenu.Trigger>
          <RNHostView matchContents>
            <Pressable
              testID="attach"
              accessibilityRole="button"
              accessibilityLabel={words.attach}
              onPress={() => setOpen(true)}
              style={styles.iconButton}
            >
              <Ionicons name="add" size={ICON} color={palettes[scheme].muted} />
            </Pressable>
          </RNHostView>
        </DropdownMenu.Trigger>
        <DropdownMenu.Items>
          <DropdownMenuItem onClick={chose(choices.photos)}>
            <DropdownMenuItem.Text>
              <Text>{words.photoLibrary}</Text>
            </DropdownMenuItem.Text>
          </DropdownMenuItem>
          <DropdownMenuItem onClick={chose(choices.camera)}>
            <DropdownMenuItem.Text>
              <Text>{words.takePhoto}</Text>
            </DropdownMenuItem.Text>
          </DropdownMenuItem>
          <DropdownMenuItem onClick={chose(choices.files)}>
            <DropdownMenuItem.Text>
              <Text>{words.files}</Text>
            </DropdownMenuItem.Text>
          </DropdownMenuItem>
        </DropdownMenu.Items>
      </DropdownMenu>
    </Host>
  );
}
