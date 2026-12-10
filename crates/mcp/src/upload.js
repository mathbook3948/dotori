function (command) {
  if (command === 'control') {
    const el = this.localName === 'label' && this.control ? this.control : this;
    return el.localName === 'input' && el.type === 'file' ? el : null;
  }
  if (command === 'watch') {
    globalThis.__over = null;
    addEventListener('dragover', (event) => { globalThis.__over = event; }, true);
    return null;
  }
  if (command === 'taken') return !!globalThis.__over && globalThis.__over.defaultPrevented;
  return null;
}
