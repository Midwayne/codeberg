import { MESSAGE_ID_ATTR, type UserMarker } from '../../lib/message-rail';

/** Read the current DOM once per measurement. Duplicate ids resolve to the first match. */
export function measureMarkers(root: HTMLElement, users: UserMarker[]) {
  if (!users.length) return [];

  const rows = new Map<string, Element>();
  for (const row of root.querySelectorAll(`[${MESSAGE_ID_ATTR}]`)) {
    const id = row.getAttribute(MESSAGE_ID_ATTR);
    if (id !== null && !rows.has(id)) rows.set(id, row);
  }

  const height = Math.max(root.scrollHeight, 1);
  const origin = root.getBoundingClientRect().top - root.scrollTop;
  const denominator = Math.max(users.length - 1, 1);

  return users.map(({ id }, index) => {
    const row = rows.get(id);
    if (!(row instanceof HTMLElement)) {
      return { id, topInContent: 0, fraction: index / denominator };
    }

    const topInContent = row.getBoundingClientRect().top - origin;
    return { id, topInContent, fraction: topInContent / height };
  });
}
