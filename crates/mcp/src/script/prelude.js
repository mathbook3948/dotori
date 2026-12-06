(() => {
  const T = '$dotori';
  const send = globalThis.__send;
  delete globalThis.__send;
  const ID = Symbol('native');
  const waiting = new Map();
  const timers = new Set();
  let next = 1;
  let late;

  const enc = (v, depth = 0, seen = []) => {
    if (depth > 32) return null;
    switch (typeof v) {
      case 'undefined': return { [T]: 'u' };
      case 'number': return Number.isFinite(v) ? v : { [T]: 'num', v: String(v) };
      case 'bigint': return Number(v);
      case 'string': case 'boolean': return v;
      case 'symbol': return String(v);
      case 'function': return { [T]: 'fn', src: Function.prototype.toString.call(v) };
    }
    if (v === null) return null;
    const id = v[ID];
    if (id !== undefined) return { [T]: 'n', id };
    if (v instanceof RegExp) return { [T]: 're', source: v.source, flags: v.flags };
    if (v instanceof Error) return { name: v.name, message: v.message };
    if (v instanceof Date) return Number.isNaN(v.getTime()) ? null : v.toISOString();
    if (seen.includes(v)) return '[Circular]';
    const inner = [...seen, v];
    if (Array.isArray(v)) return Array.from(v, (x) => enc(x, depth + 1, inner));
    const out = {};
    for (const k of Object.keys(v)) {
      const x = v[k];
      if (x !== undefined) out[k] = enc(x, depth + 1, inner);
    }
    return out;
  };

  const dec = (j) => {
    if (j === null || typeof j !== 'object') return j;
    if (Array.isArray(j)) return j.map(dec);
    switch (j[T]) {
      case undefined: break;
      case 'u': return undefined;
      case 'num': return Number(j.v);
      case 're': return new RegExp(j.source, j.flags);
      case 'n': return native(j.id, j.kind);
    }
    const out = {};
    for (const k of Object.keys(j)) {
      Object.defineProperty(out, k, { value: dec(j[k]), writable: true, enumerable: true, configurable: true });
    }
    return out;
  };

  const request = (op, body) => new Promise((resolve, reject) => {
    const id = next++;
    waiting.set(id, { resolve, reject });
    send(op, JSON.stringify({ id, ...body }));
  });

  globalThis.__settle = (id, ok, text) => {
    const slot = waiting.get(id);
    waiting.delete(id);
    if (!slot) return;
    const value = JSON.parse(text);
    if (ok) slot.resolve(dec(value));
    else slot.reject(new Error(value));
  };

  const handler = {
    get(t, name) {
      if (name === ID) return t.id;
      if (typeof name === 'symbol') return name === Symbol.toStringTag ? t.kind : undefined;
      if (name === 'then' || name === 'toJSON') return undefined;
      if (name === 'toString' || name === 'valueOf') return () => `[${t.kind}]`;
      const found = JSON.parse(send('prop', JSON.stringify({ this: t.id, name })));
      if (found === null || typeof found !== 'object' || found[T] !== 'none') return dec(found);
      return found.now ? (...args) => callNow(t.id, name, args) : (...args) => callHost(t.id, name, args);
    },
    set() { return false; },
  };
  const native = (id, kind) => new Proxy({ id, kind }, handler);

  const callHost = (id, method, args) => request('call', { this: id, method, args: args.map((a) => enc(a)) });
  const callNow = (id, method, args) => {
    const answer = JSON.parse(send('now', JSON.stringify({ this: id, method, args: args.map((a) => enc(a)) })));
    if (!answer.ok) throw new Error(answer.value);
    return dec(answer.value);
  };

  const timer = (fn, ms, args, every) => {
    const id = next++;
    timers.add(id);
    const wait = Math.max(every ? 1 : 0, Number(ms) || 0);
    const tick = () => request('timer', { ms: wait }).then(() => {
      if (!timers.has(id)) return;
      if (!every) timers.delete(id);
      fn(...args);
      if (every) tick();
    }).catch((e) => { late ??= e; });
    tick();
    return id;
  };
  globalThis.setTimeout = (fn, ms, ...args) => timer(fn, ms, args, false);
  globalThis.setInterval = (fn, ms, ...args) => timer(fn, ms, args, true);
  globalThis.clearTimeout = globalThis.clearInterval = (id) => { timers.delete(id); };
  globalThis.queueMicrotask ??= (fn) => { Promise.resolve().then(fn); };

  const log = (...args) => { send('log', JSON.stringify(args.map((a) => enc(a)))); };
  globalThis.console = { log, info: log, warn: log, error: log, debug: log };

  globalThis.__bind = (names) => {
    delete globalThis.__bind;
    names.forEach(([name, kind], id) => { globalThis[name] = native(id, kind); });
  };

  const finish = (ok, v) => send(ok ? 'done' : 'failed', JSON.stringify(ok ? { ok, value: enc(v) } : { ok, error: enc(v) }));
  globalThis.__start = () => {
    const main = globalThis.__main;
    delete globalThis.__main;
    main().then((v) => (late === undefined ? finish(true, v) : finish(false, late)), (e) => finish(false, e));
  };
})();
