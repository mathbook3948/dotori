import { Settings } from "react-native";

const LANGUAGES = "AppleLanguages";

export function preferred(): string | null {
  const languages: unknown = Settings.get(LANGUAGES);
  const first: unknown = Array.isArray(languages) ? languages[0] : null;
  return typeof first === "string" ? first : null;
}
