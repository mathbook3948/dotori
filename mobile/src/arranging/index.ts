import { chat } from "../chat";
import type { TopicInfo } from "../link/link";
import { arrangingStore } from "./store";

export const arranging = arrangingStore<TopicInfo>((ids) =>
  chat.arrangeTopics(ids),
);
