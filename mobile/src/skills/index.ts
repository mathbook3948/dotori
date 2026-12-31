import { back } from "../back";
import { connection } from "../pc";
import { skillsStore } from "./store";

export const skills = skillsStore(connection.link, back);
