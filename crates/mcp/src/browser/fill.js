function (command, arg, ...els) {
  const typing = ['', 'text', 'email', 'tel', 'number', 'search', 'url'];
  const clickable = 'button,a[href],input[type=submit],input[type=button],input[type=image],[role=button],[role=link],summary';
  const wanted = { id: 'a text input', text: 'a text field', secret: 'a password field', code: 'a text or password field', check: 'a checkbox', submit: 'a button', link: 'a button or link' };
  const prop = (el, name) => {
    for (let proto = Object.getPrototypeOf(el); proto; proto = Object.getPrototypeOf(proto)) {
      const found = Object.getOwnPropertyDescriptor(proto, name);
      if (found && found.get) return found.get.call(el);
    }
    return undefined;
  };
  const has = (el, name) => Element.prototype.hasAttribute.call(el, name);
  const shown = (el) => {
    const style = getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden') return false;
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  };
  const originOf = (url) => {
    try {
      return new URL(url, location.href).origin;
    } catch (error) {
      return '';
    }
  };
  const fields = () => Array.from(document.querySelectorAll('input, textarea, select'));
  if (command === 'remember') {
    globalThis.__before = new Map(fields().map((el) => [el, prop(el, 'value')]));
    return {};
  }
  if (command === 'changed') {
    const before = globalThis.__before || new Map();
    return fields().filter((el) => before.get(el) !== prop(el, 'value') && (before.has(el) || prop(el, 'value')));
  }
  if (command === 'check') {
    if (!['http:', 'https:'].includes(location.protocol) || !location.host) return { error: 'this page is at ' + location.protocol + ', not on a website, so dotori shows no card and fills nothing on it', by_owner: true };
    if (navigator.serviceWorker && navigator.serviceWorker.controller) return { error: 'a service worker runs this page, so dotori fills nothing on it', by_owner: true };
    const checks = [];
    const sent = [];
    for (let n = 0; n < arg.roles.length; n++) {
      const { ref, role } = arg.roles[n];
      const el = els[n];
      if (!el || !el.isConnected) return { error: '[' + ref + '] is not on the page now; read the page again' };
      const tag = el.tagName.toLowerCase();
      const type = tag === 'input' ? (el.getAttribute('type') || '').toLowerCase() : '';
      const text = tag === 'textarea' || (tag === 'input' && typing.includes(type));
      const password = tag === 'input' && type === 'password';
      const what = tag + (type ? ' ' + type : '');
      if ((role === 'text' || role === 'id') && password) return { error: '[' + ref + '] is a password field; give it the kind secret' };
      const fits = {
        id: tag === 'input' && typing.includes(type),
        text: text,
        secret: password,
        code: text || password,
        check: (tag === 'input' && type === 'checkbox') || el.getAttribute('role') === 'checkbox',
        submit: el.matches(clickable),
        link: el.matches(clickable),
      }[role];
      if (!fits) return { error: '[' + ref + '] is ' + what + ', not ' + wanted[role] };
      if (role !== 'check' && !shown(el)) return { error: '[' + ref + '] is hidden on the page' };
      if (['id', 'text', 'secret', 'code'].includes(role) && (el.disabled || el.readOnly)) return { error: '[' + ref + '] does not take text now' };
      if (role === 'check') checks.push({ ref, on: el.checked === undefined ? el.getAttribute('aria-checked') === 'true' : !!el.checked });
      if (['id', 'text', 'secret', 'code', 'submit'].includes(role)) sent.push({ ref, el, role });
    }
    const formOf = (el) => (['input', 'textarea', 'select', 'button'].includes(el.tagName.toLowerCase()) ? prop(el, 'form') || null : null);
    const forms = new Set(sent.map(({ el }) => formOf(el)));
    if (forms.size > 1) return { error: 'the fields and the button are not in one form on the page', by_owner: true };
    const form = sent.length ? formOf(sent[0].el) : null;
    if (form) {
      let action = prop(form, 'action');
      for (const { el, role } of sent) {
        if (role !== 'submit' || !['button', 'input'].includes(el.tagName.toLowerCase())) continue;
        if (has(el, 'formaction')) action = prop(el, 'formAction');
      }
      if (originOf(action) !== location.origin) return { error: 'the form sends what is typed to another site than this page', by_owner: true };
    }
    const secret = sent.find(({ role }) => role === 'secret');
    const named = (scope) => {
      const ids = Array.from(scope.querySelectorAll('input')).filter((el) => {
        const type = (el.getAttribute('type') || '').toLowerCase();
        return type !== 'password' && String(prop(el, 'value') || '').trim();
      });
      const tokens = (el) => (el.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/);
      const found = ids.find((el) => tokens(el).includes('username')) || ids.find((el) => (el.getAttribute('type') || '').toLowerCase() === 'email');
      return found ? String(prop(found, 'value')).trim() : null;
    };
    const account = secret ? (form && named(form)) || named(document) : null;
    return { origin: location.origin, host: location.host, path: location.pathname, href: location.href, checks, account };
  }
  const el = els[0];
  if (!el || !el.isConnected) return { error: 'changed' };
  if (command === 'at') {
    const target = shown(el) ? el : (el.labels && el.labels[0]) || el.parentElement || el;
    target.scrollIntoView({ block: 'center', inline: 'center' });
    const rect = target.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  }
  if (command === 'focus') {
    el.focus();
    if (el.select) el.select();
    return { focused: el.getRootNode().activeElement === el };
  }
  if (command === 'focused') return { focused: el.getRootNode().activeElement === el };
  if (command === 'landed') return { landed: prop(el, 'value') === arg };
  if (command === 'checked') {
    return { checked: el.checked === undefined ? el.getAttribute('aria-checked') === 'true' : !!el.checked };
  }
  if (command === 'clear') {
    el.value = '';
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return {};
  }
  return { error: 'unknown' };
}
