// Just enough of React to run one component's state and effects without a page: its answer is looked at,
// never drawn. Changes made in one go are taken together, as React does.
let app = null, at = 0;
const same = (a, b) => a && b && a.length === b.length && a.every((x, i) => Object.is(x, b[i]));

export function mount(component) {
  app?.end();
  const me = { hooks: [], tree: null, rounds: 0, waiting: false, after: () => {},
    end() { me.ended = true; for (const h of me.hooks) h.clean?.(); },
    render() {
      me.waiting = false;
      if (me.ended) return;
      if (++me.rounds > 5000) throw new Error('it renders without end');
      app = me; at = 0;
      me.tree = component();
      for (const h of me.hooks) if (h.run) { const run = h.run; h.run = null; h.clean?.(); h.clean = run() || undefined; }
      me.after();
    },
  };
  app = me;
  me.render();
  return me;
}
const hook = (make) => (app.hooks[at] ??= make(), app.hooks[at++]);

export function useState(first) {
  const me = app;
  const h = hook(() => {
    const it = { value: typeof first === 'function' ? first() : first, next: [] };
    it.set = (v) => { it.next.push(v); if (!me.waiting) { me.waiting = true; queueMicrotask(me.render); } };
    return it;
  });
  for (const v of h.next.splice(0)) h.value = typeof v === 'function' ? v(h.value) : v;
  return [h.value, h.set];
}
export const useRef = (first) => hook(() => ({ ref: { current: first } })).ref;
export function useMemo(make, deps) {
  const h = hook(() => ({}));
  if (!same(h.deps, deps)) { h.value = make(); h.deps = deps; }
  return h.value;
}
export const useCallback = (f, deps) => useMemo(() => f, deps);
export function useEffect(run, deps) {
  const h = hook(() => ({}));
  if (!deps || !same(h.deps, deps)) { h.run = run; h.deps = deps; }
}
export const useLayoutEffect = useEffect;
export const memo = (c) => c;
export default { useState, useRef, useMemo, useCallback, useEffect, useLayoutEffect, memo };
