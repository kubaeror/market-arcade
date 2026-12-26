/** Export and technical-identifier helpers.
 *
 * Player-facing copy/labels should use catalog names; raw internal ids are only
 * surfaced in explicit technical `<details>`, tooltips or support/export
 * columns. This module centralizes the formatting so those surfaces stay
 * consistent. */

import { resolveSkuName, type SkuNameSource } from './itemNames'
import { shortRef } from './actorLabels'

/** Formats an internal identifier for an explicit technical/support surface. */
export function formatTechnicalIdTag(id: string | null | undefined): string {
  const raw = id?.trim()
  if (!raw) {
    return '—'
  }
  if (raw.startsWith('inst_')) {
    return `Instance ID: ${raw}`
  }
  if (raw.startsWith('stk_')) {
    return `Stack ID: ${raw}`
  }
  if (
    raw.startsWith('skin-') ||
    raw.startsWith('sticker-') ||
    raw.startsWith('crate-') ||
    raw.startsWith('key-') ||
    raw.startsWith('agent-') ||
    raw.startsWith('music_kit-') ||
    raw.startsWith('pin-') ||
    raw.startsWith('patch-') ||
    raw.startsWith('graffiti-') ||
    raw.startsWith('collectible-')
  ) {
    return `SKU: ${raw}`
  }
  return `ID: ${raw}`
}

/** Compact instance/stack reference safe for secondary UI labels. */
export function formatInstanceRef(id: string | null | undefined): string {
  const raw = id?.trim()
  if (!raw) {
    return '—'
  }
  return `instance ${shortRef(raw)}`
}

/** Human-readable item name for exports: explicit name, catalog lookup, then
 * the shared readable fallback (never a raw id as primary copy). */
export function exportItemName(
  sku: string | null | undefined,
  names?: SkuNameSource,
  fallbackName?: string | null,
): string {
  const explicit = fallbackName?.trim()
  if (explicit) {
    return explicit
  }
  const trimmed = sku?.trim()
  if (!trimmed) {
    return 'Unknown item'
  }
  return resolveSkuName(trimmed, names)
}

/** Escapes one CSV cell and prevents spreadsheet formula injection. */
export function csvExportCell(value: string | number | null | undefined, userText = true): string {
  const text = value == null ? '' : String(value)
  const guarded = userText && /^[=+\-@]/.test(text) ? `'${text}` : text
  if (/[",\n\r]/.test(guarded)) {
    return `"${guarded.replace(/"/g, '""')}"`
  }
  return guarded
}

/** Joins a CSV header and rows using CRLF line endings. */
export function toCsv(header: readonly string[], rows: ReadonlyArray<ReadonlyArray<string>>): string {
  return [header.join(','), ...rows.map((row) => row.join(','))].join('\r\n')
}
