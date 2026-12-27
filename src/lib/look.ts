/** Bumped when the app gets a new look that everybody should see once. */
export const LOOK = 3;

/**
 * Stored settings from before the current look: they get its theme and corners once. What is
 * picked after that stays. Everything else is kept.
 */
export function withNewLook<T extends { theme: string; corners: string; look: number }>(stored: Partial<T>, defaults: T): T {
  const s = { ...defaults, ...stored };
  if (stored.look === LOOK) return s;
  return { ...s, theme: defaults.theme, corners: defaults.corners, look: LOOK };
}
