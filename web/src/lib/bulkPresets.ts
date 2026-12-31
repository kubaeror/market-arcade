/** Pure helpers for T25/T26 profile bulk presets and basket templates.
 *
 * Mirrors the engine validation/caps in `crates/engine/src/profile_preferences.rs`.
 * Presets only fill modal fields; templates only pre-stage guarded legs. No
 * helper executes an economic action.
 */

export const PROFILE_PREFERENCES_SCHEMA_VERSION = 1
export const BULK_PRESETS_MAX = 20
export const BASKET_TEMPLATES_MAX = 10
export const BULK_PRESET_NAME_MAX_CHARS = 48
export const BULK_PRESET_ID_MAX_CHARS = 48
export const BULK_PRESET_SKU_FILTERS_MAX = 20
export const BULK_PRESET_SKU_MAX_CHARS = 96
export const BULK_PRESET_GROUP_QTY_MAX = 10_000
export const BULK_PRESET_PRICE_OFFSET_BPS_MIN = -5_000
export const BULK_PRESET_PRICE_OFFSET_BPS_MAX = 5_000
export const BASKET_TEMPLATE_LEGS_MAX = 10
export const BASKET_TEMPLATE_QTY_MAX = 1_000_000
export const BASKET_TEMPLATE_MAX_PRICE_CENTS = 1_000_000_000
export const PROFILE_PREFERENCES_MAX_BYTES = 32_768
export const BULK_CSV_MAX_QTY = 1_000_000

export type BulkPresetKind = 'listing' | 'vault_sell'
export type BulkPresetSort = 'value' | 'float' | 'rarity' | 'liquidity'
export type BulkSortDir = 'asc' | 'desc'

export interface BulkPreset {
  id: string
  name: string
  kind: BulkPresetKind
  price_offset_bps: number
  sku_filters: string[]
  group_qty_cap: number
  sort_by: BulkPresetSort
  sort_dir: BulkSortDir
}

export interface BasketTemplateLeg {
  sku: string
  qty: number
  price_cents: number
}

export interface BasketTemplate {
  id: string
  name: string
  legs: BasketTemplateLeg[]
}

export interface ProfilePreferences {
  schema_version: number
  bulk_presets: BulkPreset[]
  basket_templates: BasketTemplate[]
}

export interface ProfilePreferencesPatch {
  schema_version?: number
  bulk_presets?: BulkPreset[]
  basket_templates?: BasketTemplate[]
}

export interface ProfilePreferencesResponse extends ProfilePreferences {
  revision: number
  world_time_ms: number
}

export interface ProfilePreferencesState {
  usable: boolean
  error: string | null
  preferences: ProfilePreferences
}

export type ValidationResult<T> = { ok: true; value: T } | { ok: false; error: string }
export type PreferencesValidationResult =
  | { ok: true; preferences: ProfilePreferences }
  | { ok: false; error: string }

const BULK_PRESET_KINDS: ReadonlySet<string> = new Set(['listing', 'vault_sell'])
const BULK_PRESET_SORTS: ReadonlySet<string> = new Set(['value', 'float', 'rarity', 'liquidity'])
const BULK_SORT_DIRS: ReadonlySet<string> = new Set(['asc', 'desc'])
const SAFE_ID = /^[A-Za-z0-9_-]{1,48}$/
const SAFE_SKU = /^[A-Za-z0-9_-]{1,96}$/

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function hasOnlyKeys(value: Record<string, unknown>, allowed: readonly string[]): boolean {
  return Object.keys(value).every((key) => allowed.includes(key))
}

function hasControlChars(value: string): boolean {
  for (const char of value) {
    const code = char.charCodeAt(0)
    if (code < 32 || code === 127) {
      return true
    }
  }
  return false
}

function canonicalSkuFilters(raw: unknown, dedupe: boolean): ValidationResult<string[]> {
  if (!Array.isArray(raw)) {
    return { ok: false, error: 'SKU filters must be an array.' }
  }
  if (raw.length > BULK_PRESET_SKU_FILTERS_MAX && !dedupe) {
    return {
      ok: false,
      error: `At most ${BULK_PRESET_SKU_FILTERS_MAX} SKU filters are allowed.`,
    }
  }
  const out: string[] = []
  const seen = new Set<string>()
  for (const entry of raw) {
    if (typeof entry !== 'string') {
      return { ok: false, error: 'SKU filters must be strings.' }
    }
    const trimmed = entry.trim()
    if (!SAFE_SKU.test(trimmed)) {
      return { ok: false, error: 'SKU filters must be non-empty safe SKU ids.' }
    }
    if (seen.has(trimmed)) {
      if (!dedupe) {
        return { ok: false, error: `Duplicate SKU filter "${trimmed}".` }
      }
      continue
    }
    seen.add(trimmed)
    out.push(trimmed)
  }
  if (out.length > BULK_PRESET_SKU_FILTERS_MAX) {
    return {
      ok: false,
      error: `At most ${BULK_PRESET_SKU_FILTERS_MAX} SKU filters are allowed.`,
    }
  }
  return { ok: true, value: out }
}

function validatePresetInternal(raw: unknown, dedupeFilters: boolean): ValidationResult<BulkPreset> {
  if (!isRecord(raw)) {
    return { ok: false, error: 'Preset must be an object.' }
  }
  if (
    !hasOnlyKeys(raw, [
      'id',
      'name',
      'kind',
      'price_offset_bps',
      'sku_filters',
      'group_qty_cap',
      'sort_by',
      'sort_dir',
    ])
  ) {
    return { ok: false, error: 'Preset contains unknown fields.' }
  }
  const id = typeof raw.id === 'string' ? raw.id.trim() : ''
  if (!SAFE_ID.test(id)) {
    return { ok: false, error: 'Preset id must match [A-Za-z0-9_-]{1,48}.' }
  }
  const name = typeof raw.name === 'string' ? raw.name.trim() : ''
  if (
    name.length === 0 ||
    name.length > BULK_PRESET_NAME_MAX_CHARS ||
    hasControlChars(name)
  ) {
    return {
      ok: false,
      error: `Preset name must be 1–${BULK_PRESET_NAME_MAX_CHARS} characters without control characters.`,
    }
  }
  if (typeof raw.kind !== 'string' || !BULK_PRESET_KINDS.has(raw.kind)) {
    return { ok: false, error: 'Preset kind must be "listing" or "vault_sell".' }
  }
  const offset = raw.price_offset_bps
  if (
    typeof offset !== 'number' ||
    !Number.isInteger(offset) ||
    offset < BULK_PRESET_PRICE_OFFSET_BPS_MIN ||
    offset > BULK_PRESET_PRICE_OFFSET_BPS_MAX
  ) {
    return {
      ok: false,
      error: `Price offset must be between ${BULK_PRESET_PRICE_OFFSET_BPS_MIN} and ${BULK_PRESET_PRICE_OFFSET_BPS_MAX} bps.`,
    }
  }
  const filters = canonicalSkuFilters(raw.sku_filters ?? [], dedupeFilters)
  if (!filters.ok) {
    return filters
  }
  const qtyCap = raw.group_qty_cap
  if (
    typeof qtyCap !== 'number' ||
    !Number.isInteger(qtyCap) ||
    qtyCap < 1 ||
    qtyCap > BULK_PRESET_GROUP_QTY_MAX
  ) {
    return {
      ok: false,
      error: `Group quantity cap must be between 1 and ${BULK_PRESET_GROUP_QTY_MAX}.`,
    }
  }
  if (typeof raw.sort_by !== 'string' || !BULK_PRESET_SORTS.has(raw.sort_by)) {
    return { ok: false, error: 'Preset sort field is invalid.' }
  }
  if (typeof raw.sort_dir !== 'string' || !BULK_SORT_DIRS.has(raw.sort_dir)) {
    return { ok: false, error: 'Preset sort direction is invalid.' }
  }
  return {
    ok: true,
    value: {
      id,
      name,
      kind: raw.kind as BulkPresetKind,
      price_offset_bps: offset,
      sku_filters: filters.value,
      group_qty_cap: qtyCap,
      sort_by: raw.sort_by as BulkPresetSort,
      sort_dir: raw.sort_dir as BulkSortDir,
    },
  }
}

/** Validates one bulk preset strictly (duplicate SKU filters rejected). */
export function validateBulkPreset(raw: unknown): ValidationResult<BulkPreset> {
  return validatePresetInternal(raw, false)
}

function validateTemplateLeg(raw: unknown): ValidationResult<BasketTemplateLeg> {
  if (!isRecord(raw)) {
    return { ok: false, error: 'Template leg must be an object.' }
  }
  if (!hasOnlyKeys(raw, ['sku', 'qty', 'price_cents'])) {
    return { ok: false, error: 'Template leg contains unknown fields.' }
  }
  const sku = typeof raw.sku === 'string' ? raw.sku.trim() : ''
  if (!SAFE_SKU.test(sku)) {
    return { ok: false, error: 'Template leg SKU is malformed.' }
  }
  const qty = raw.qty
  if (
    typeof qty !== 'number' ||
    !Number.isInteger(qty) ||
    qty < 1 ||
    qty > BASKET_TEMPLATE_QTY_MAX
  ) {
    return {
      ok: false,
      error: `Template leg quantity must be between 1 and ${BASKET_TEMPLATE_QTY_MAX}.`,
    }
  }
  const price = raw.price_cents
  if (
    typeof price !== 'number' ||
    !Number.isInteger(price) ||
    price < 1 ||
    price > BASKET_TEMPLATE_MAX_PRICE_CENTS
  ) {
    return {
      ok: false,
      error: `Template leg price must be between 1 and ${BASKET_TEMPLATE_MAX_PRICE_CENTS} cents.`,
    }
  }
  return { ok: true, value: { sku, qty, price_cents: price } }
}

function validateTemplate(raw: unknown): ValidationResult<BasketTemplate> {
  if (!isRecord(raw)) {
    return { ok: false, error: 'Basket template must be an object.' }
  }
  if (!hasOnlyKeys(raw, ['id', 'name', 'legs'])) {
    return { ok: false, error: 'Basket template contains unknown fields.' }
  }
  const id = typeof raw.id === 'string' ? raw.id.trim() : ''
  if (!SAFE_ID.test(id)) {
    return { ok: false, error: 'Basket template id must match [A-Za-z0-9_-]{1,48}.' }
  }
  const name = typeof raw.name === 'string' ? raw.name.trim() : ''
  if (
    name.length === 0 ||
    name.length > BULK_PRESET_NAME_MAX_CHARS ||
    hasControlChars(name)
  ) {
    return {
      ok: false,
      error: `Basket template name must be 1–${BULK_PRESET_NAME_MAX_CHARS} characters without control characters.`,
    }
  }
  if (!Array.isArray(raw.legs)) {
    return { ok: false, error: 'Basket template legs must be an array.' }
  }
  if (raw.legs.length === 0 || raw.legs.length > BASKET_TEMPLATE_LEGS_MAX) {
    return {
      ok: false,
      error: `Basket template needs 1–${BASKET_TEMPLATE_LEGS_MAX} legs.`,
    }
  }
  const legs: BasketTemplateLeg[] = []
  const seen = new Set<string>()
  for (const rawLeg of raw.legs) {
    const validated = validateTemplateLeg(rawLeg)
    if (!validated.ok) {
      return validated
    }
    if (seen.has(validated.value.sku)) {
      return { ok: false, error: `Duplicate SKU "${validated.value.sku}" in template.` }
    }
    seen.add(validated.value.sku)
    legs.push(validated.value)
  }
  return { ok: true, value: { id, name, legs } }
}

export function defaultProfilePreferences(): ProfilePreferences {
  return {
    schema_version: PROFILE_PREFERENCES_SCHEMA_VERSION,
    bulk_presets: [],
    basket_templates: [],
  }
}

/** Validates and canonicalizes a stored/API ProfilePreferences document. */
export function validateProfilePreferences(raw: unknown): PreferencesValidationResult {
  if (!isRecord(raw)) {
    return { ok: false, error: 'Profile preferences must be an object.' }
  }
  if (
    !hasOnlyKeys(raw, [
      'schema_version',
      'bulk_presets',
      'basket_templates',
      'revision',
      'world_time_ms',
    ])
  ) {
    return { ok: false, error: 'Profile preferences contain unknown fields.' }
  }
  if (raw.schema_version !== PROFILE_PREFERENCES_SCHEMA_VERSION) {
    return {
      ok: false,
      error: `Unsupported profile preferences schema version (expected ${PROFILE_PREFERENCES_SCHEMA_VERSION}).`,
    }
  }
  if (!Array.isArray(raw.bulk_presets) || !Array.isArray(raw.basket_templates)) {
    return { ok: false, error: 'Profile preference lists are malformed.' }
  }
  if (raw.bulk_presets.length > BULK_PRESETS_MAX) {
    return { ok: false, error: `At most ${BULK_PRESETS_MAX} bulk presets are allowed.` }
  }
  if (raw.basket_templates.length > BASKET_TEMPLATES_MAX) {
    return {
      ok: false,
      error: `At most ${BASKET_TEMPLATES_MAX} basket templates are allowed.`,
    }
  }
  const presets: BulkPreset[] = []
  const seenIds = new Set<string>()
  const seenNames = new Set<string>()
  for (const rawPreset of raw.bulk_presets) {
    const validated = validatePresetInternal(rawPreset, true)
    if (!validated.ok) {
      return validated
    }
    const preset = validated.value
    if (seenIds.has(preset.id)) {
      return { ok: false, error: `Duplicate profile preference id "${preset.id}".` }
    }
    seenIds.add(preset.id)
    const nameKey = `${preset.kind}:${preset.name.toLowerCase()}`
    if (seenNames.has(nameKey)) {
      return {
        ok: false,
        error: `Duplicate bulk preset name "${preset.name}" for this action.`,
      }
    }
    seenNames.add(nameKey)
    presets.push(preset)
  }
  const templates: BasketTemplate[] = []
  for (const rawTemplate of raw.basket_templates) {
    const validated = validateTemplate(rawTemplate)
    if (!validated.ok) {
      return validated
    }
    const template = validated.value
    if (seenIds.has(template.id)) {
      return { ok: false, error: `Duplicate profile preference id "${template.id}".` }
    }
    seenIds.add(template.id)
    templates.push(template)
  }
  const preferences: ProfilePreferences = {
    schema_version: PROFILE_PREFERENCES_SCHEMA_VERSION,
    bulk_presets: presets,
    basket_templates: templates,
  }
  const bytes = new TextEncoder().encode(JSON.stringify(preferences)).length
  if (bytes > PROFILE_PREFERENCES_MAX_BYTES) {
    return {
      ok: false,
      error: `Profile preferences exceed ${PROFILE_PREFERENCES_MAX_BYTES} bytes.`,
    }
  }
  return { ok: true, preferences }
}

/** Returns a disabled/default state when persisted preferences are malformed. */
export function parseProfilePreferencesState(raw: unknown): ProfilePreferencesState {
  const validated = validateProfilePreferences(raw)
  if (!validated.ok) {
    return {
      usable: false,
      error: validated.error,
      preferences: defaultProfilePreferences(),
    }
  }
  return { usable: true, error: null, preferences: validated.preferences }
}

/** Applies a deterministic price offset in basis points to integer cents. */
export function applyPriceOffsetCents(baseCents: number, offsetBps: number): number | null {
  if (
    !Number.isFinite(baseCents) ||
    !Number.isFinite(offsetBps) ||
    !Number.isInteger(baseCents) ||
    !Number.isInteger(offsetBps) ||
    baseCents <= 0 ||
    offsetBps < BULK_PRESET_PRICE_OFFSET_BPS_MIN ||
    offsetBps > BULK_PRESET_PRICE_OFFSET_BPS_MAX
  ) {
    return null
  }
  const factor = 10_000 + offsetBps
  if (factor <= 0) {
    return null
  }
  const result = Math.floor((baseCents * factor) / 10_000)
  return Number.isSafeInteger(result) && result > 0 ? result : null
}

const RARITY_RANKS: Record<string, number> = {
  rarity_common: 0,
  rarity_default: 0,
  rarity_common_highlight: 0,
  rarity_common_weapon: 1,
  rarity_uncommon_weapon: 2,
  rarity_rare: 3,
  rarity_rare_weapon: 3,
  rarity_rare_character: 3,
  rarity_mythical: 4,
  rarity_mythical_weapon: 4,
  rarity_mythical_character: 4,
  rarity_legendary: 5,
  rarity_legendary_weapon: 5,
  rarity_legendary_character: 5,
  rarity_ancient: 6,
  rarity_ancient_weapon: 6,
  rarity_ancient_character: 6,
  rarity_contraband: 7,
  rarity_contraband_weapon: 7,
}

export function rarityRankOf(rarity: string | null | undefined): number {
  if (!rarity) {
    return 0
  }
  return RARITY_RANKS[rarity.trim().toLowerCase()] ?? 0
}

export function liquidityRankOf(tier: string | number | null | undefined): number {
  if (typeof tier === 'number') {
    return Number.isFinite(tier) ? tier : 0
  }
  if (typeof tier !== 'string') {
    return 0
  }
  switch (tier.trim().toLowerCase()) {
    case 'high':
    case 'very_high':
    case 'deep':
      return 3
    case 'medium':
    case 'mid':
    case 'normal':
      return 2
    case 'low':
    case 'thin':
      return 1
    default:
      return 0
  }
}

export interface BulkSortMetrics {
  valueCents: number
  floatMicro: number | null
  rarityRank?: number | string | null
  liquidityRank?: number | string | null
}

function compareSku(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0
}

function sortMetricValue(
  sortBy: BulkPresetSort,
  metrics: BulkSortMetrics,
): { present: boolean; value: number } {
  switch (sortBy) {
    case 'value':
      return { present: true, value: metrics.valueCents }
    case 'float':
      return metrics.floatMicro == null
        ? { present: false, value: Number.POSITIVE_INFINITY }
        : { present: true, value: metrics.floatMicro }
    case 'rarity':
      return {
        present: true,
        value:
          typeof metrics.rarityRank === 'number'
            ? metrics.rarityRank
            : rarityRankOf(metrics.rarityRank ?? undefined),
      }
    case 'liquidity':
      return { present: true, value: liquidityRankOf(metrics.liquidityRank) }
  }
}

/** Deterministic group sort with SKU ascending tie-break and missing floats last. */
export function sortBulkGroups<T extends { sku: string }>(
  items: T[],
  sortBy: BulkPresetSort,
  sortDir: BulkSortDir,
  metrics: (item: T) => BulkSortMetrics,
): T[] {
  const direction = sortDir === 'asc' ? 1 : -1
  return [...items].sort((a, b) => {
    const left = sortMetricValue(sortBy, metrics(a))
    const right = sortMetricValue(sortBy, metrics(b))
    if (left.present !== right.present) {
      return left.present ? -1 : 1
    }
    if (left.present && left.value !== right.value) {
      return (left.value - right.value) * direction
    }
    return compareSku(a.sku, b.sku)
  })
}

/** Case-insensitive SKU/name substring filter applied by saved presets. */
export function filterBySkuFilters<T extends { sku: string; name?: string }>(
  items: T[],
  filters: readonly string[],
): T[] {
  const needles = filters
    .map((filter) => filter.trim().toLowerCase())
    .filter((filter) => filter.length > 0)
  if (needles.length === 0) {
    return [...items]
  }
  return items.filter((item) => {
    const sku = item.sku.toLowerCase()
    const name = (item.name ?? '').toLowerCase()
    return needles.some((needle) => sku.includes(needle) || name.includes(needle))
  })
}

/** Clamps a requested group quantity to 1..cap when a cap is positive. */
export function capGroupQty(qty: number, cap: number | null | undefined): number {
  const safeQty = Math.max(1, Math.floor(qty))
  if (cap == null || !Number.isFinite(cap) || cap <= 0) {
    return safeQty
  }
  return Math.max(1, Math.min(safeQty, Math.floor(cap)))
}

/** Creates a bounded client-side preset/template id. */
export function createPreferenceId(prefix: 'preset' | 'template'): string {
  const random =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID().replace(/-/g, '').slice(0, 10)
      : Math.random().toString(36).slice(2, 12)
  return `${prefix}_${Date.now().toString(36)}_${random}`.slice(0, BULK_PRESET_ID_MAX_CHARS)
}

/** Parses an editable percent offset (e.g. `-2.5`) into integer bps; blank = 0. */
export function parsePriceOffsetPercent(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) {
    return 0
  }
  if (!/^[+-]?\d+(\.\d{1,2})?$/.test(trimmed)) {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value)) {
    return null
  }
  const bps = Math.round(value * 100)
  if (bps < BULK_PRESET_PRICE_OFFSET_BPS_MIN || bps > BULK_PRESET_PRICE_OFFSET_BPS_MAX) {
    return null
  }
  return bps
}

/** Formats integer bps as a compact percent input string without `%`. */
export function formatPriceOffsetPercent(bps: number): string {
  if (!Number.isFinite(bps)) {
    return ''
  }
  return String(bps / 100)
}

/** Splits a SKU filter input on commas/newlines, trimming and dropping blanks. */
export function parseFilterTerms(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((value) => value.trim())
    .filter((value) => value.length > 0)
}

/** Parses an editable group quantity cap; invalid/empty returns null. */
export function parseQtyCap(text: string): number | null {
  const trimmed = text.trim()
  if (!/^\d+$/.test(trimmed)) {
    return null
  }
  const value = Number(trimmed)
  return Number.isInteger(value) && value >= 1 && value <= 10_000 ? value : null
}
