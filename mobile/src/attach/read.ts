export function base64Of(
  _uri: string,
  file: Blob | undefined,
): Promise<string> {
  return new Promise((resolve, reject) => {
    if (file === undefined) {
      reject(new Error("the browser gave no file to read"));
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      const said = String(reader.result);
      resolve(said.slice(said.indexOf(",") + 1));
    };
    reader.onerror = () => reject(reader.error ?? new Error("unread"));
    reader.readAsDataURL(file);
  });
}
