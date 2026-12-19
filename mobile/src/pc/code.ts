const CODE = /^dotori:\/\/[^#\s]+#\S+$/;

export const CONNECT = "/connect";

export function invited(path: string): string | null {
  const said = path.trim();
  return CODE.test(said) ? said : null;
}
