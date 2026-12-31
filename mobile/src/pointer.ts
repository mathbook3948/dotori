declare const matchMedia: (query: string) => { readonly matches: boolean };

export const POINTED = matchMedia("(pointer: fine)").matches;
