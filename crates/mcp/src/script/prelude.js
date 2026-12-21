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

  const dialogs = new Map();
  const dialogsOf = (id) => {
    if (!dialogs.has(id)) dialogs.set(id, { listeners: [], waiters: [], polling: false, listening: false, open: 0, seen: 0 });
    return dialogs.get(id);
  };
  const dialog = (id, info) => {
    const state = dialogsOf(id);
    let answered = false;
    state.open += 1;
    const answer = (accept, text, byRule) => {
      if (answered) return Promise.reject(new Error('the dialog is already answered'));
      answered = true;
      const sent = callHost(id, '__answerDialog', [info.id, accept, text === undefined ? null : String(text), byRule]);
      return sent.finally(() => { state.open -= 1; settleDialogs(id); });
    };
    return {
      made: { type: () => info.type, message: () => info.message, defaultValue: () => info.defaultValue,
        accept: (text) => answer(true, text, false), dismiss: () => answer(false, undefined, false) },
      byRule: () => answer(false, undefined, true),
      answered: () => answered,
    };
  };
  const settleDialogs = (id) => {
    const state = dialogsOf(id);
    if (state.listeners.length || state.waiters.length) {
      if (!state.listening) callNow(id, '__listenDialogs', []);
      state.listening = true;
      pollDialogs(id);
    } else if (state.listening && !state.polling && !state.open) {
      state.listening = false;
      callNow(id, '__unlistenDialogs', []);
    }
  };
  const pollDialogs = (id) => {
    const state = dialogsOf(id);
    if (state.polling) return;
    state.polling = true;
    request('standing', { this: id, method: '__nextDialog', args: [state.seen] }).then(async (info) => {
      state.polling = false;
      state.seen = info.id;
      const { made, byRule, answered } = dialog(id, info);
      const waiters = state.waiters.splice(0);
      const listeners = state.listeners.slice();
      state.listeners = state.listeners.filter((l) => !l.once);
      if (!waiters.length && !listeners.length) {
        await byRule().catch(() => {});
      } else {
        waiters.forEach((w) => w(made));
        for (const l of listeners) {
          try { await l.fn(made); } catch (e) { late ??= e; }
        }
        if (!waiters.length && !answered()) await made.dismiss().catch(() => {});
      }
      settleDialogs(id);
    }, () => { state.polling = false; });
  };
  const DIALOG_CALLS = new Set(['on', 'once', 'addListener', 'off', 'removeListener', 'waitForEvent']);
  const dialogCall = (t, page, name, args) => {
    const [event, fn] = args;
    if (event !== 'dialog') return callHost(t.id, name, args);
    const state = dialogsOf(t.id);
    if (name === 'waitForEvent') {
      const waited = new Promise((resolve) => state.waiters.push(resolve));
      settleDialogs(t.id);
      return waited;
    }
    if (typeof fn !== 'function') throw new TypeError('a dialog listener must be a function');
    if (name === 'off' || name === 'removeListener') {
      state.listeners = state.listeners.filter((l) => l.fn !== fn);
      settleDialogs(t.id);
      return page;
    }
    state.listeners.push({ fn, once: name === 'once' });
    settleDialogs(t.id);
    return page;
  };

  const handler = {
    get(t, name, page) {
      if (name === ID) return t.id;
      if (t.kind === 'page' && DIALOG_CALLS.has(name)) return (...args) => dialogCall(t, page, name, args);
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
