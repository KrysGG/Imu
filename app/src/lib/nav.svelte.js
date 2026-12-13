/** A tab (library/browse/extensions) plus a stack of pages pushed on top of it. */
// immersive: the player is open, so the sidebar is hidden entirely.
export const nav = $state({ tab: "home", stack: [], immersive: false });

// Tabs visited before this one, for the Android back button.
const visited = [];
export const go = (tab) => {
  if (tab !== nav.tab) visited.push(nav.tab);
  nav.tab = tab;
  nav.stack = [];
};
/** Back to the tab before this one (not recorded again); false when there is none. */
export const prevTab = () => {
  const t = visited.pop();
  if (t == null) return false;
  nav.tab = t;
  nav.stack = [];
  return true;
};
export const push = (page) => nav.stack.push(page);
export const back = () => nav.stack.pop();
export const top = () => nav.stack.at(-1);
