/** Clamp a requested page into the valid `1..totalPages` range. */
export function clampPage(page: number, totalPages: number): number {
  const max = Math.max(1, Math.floor(totalPages) || 1)
  if (!Number.isFinite(page)) {
    return 1
  }
  return Math.min(max, Math.max(1, Math.trunc(page)))
}
