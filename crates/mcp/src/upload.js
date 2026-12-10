function (command) {
  if (command === 'control') {
    const el = this.localName === 'label' && this.control ? this.control : this;
    return el.localName === 'input' && el.type === 'file' ? el : null;
  }
  if (command === 'watch') {
    const watch = { over: null };
    watch.listener = (event) => { watch.over = event; };
    addEventListener('dragover', watch.listener, true);
    globalThis.__watch = watch;
    return null;
  }
  if (command === 'taken') {
    const watch = globalThis.__watch;
    removeEventListener('dragover', watch.listener, true);
    return !!watch.over && watch.over.defaultPrevented;
  }
  return null;
}
