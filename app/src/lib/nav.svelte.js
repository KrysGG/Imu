/** A tab (library/browse/extensions) plus a stack of pages pushed on top of it. */
// immersive: the player is open, so the sidebar is hidden entirely.
export const nav = $state({ tab: "home", stack: [], immersive: false });

export const go = (tab) => {
  nav.tab = tab;
  nav.stack = [];
};
export const push = (page) => nav.stack.push(page);
export const back = () => nav.stack.pop();
export const top = () => nav.stack.at(-1);
