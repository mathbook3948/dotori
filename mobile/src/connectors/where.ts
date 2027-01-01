export const CONNECTORS = "/connectors";
export const CONNECTOR_ITEM = "/connector-item";
export const CONNECTOR_ADD = "/connector-add";
export const CONNECTOR_FORM = "/connector-form";
export const ADD_ITEM = "add";
export const OWN_PRESET = "own";

export function cardItem(id: number): string {
  return `form-${String(id)}`;
}
