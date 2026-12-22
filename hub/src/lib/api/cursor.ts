/**
 * Opaque keyset cursors: base64url of {v, id}, the sort value and the id of
 * the last row on a page. Never expose the shape.
 */
export interface Cursor {
  v: string | number;
  id: string;
}

export function encodeCursor(c: Cursor): string {
  return btoa(JSON.stringify(c)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function decodeCursor(s: string | undefined): Cursor | null {
  if (!s) return null;
  try {
    const parsed = JSON.parse(atob(s.replace(/-/g, "+").replace(/_/g, "/")));
    if (typeof parsed?.id !== "string") return null;
    return parsed as Cursor;
  } catch {
    return null;
  }
}
