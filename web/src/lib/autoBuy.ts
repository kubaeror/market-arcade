import { centsToInput, humanizeKey, parseUsdToCents } from './format'
import type { AutoBuyRule, AutoBuyRuleRequest } from '../api/types'

export const AUTO_BUY_PATTERN_TIERS = [
  { value: 'ruby', label: 'Ruby' },
  { value: 'sapphire', label: 'Sapphire' },
  { value: 'black_pearl', label: 'Black Pearl' },
  { value: 'emerald', label: 'Emerald' },
  { value: 'blue_gem', label: 'Blue Gem' },
  { value: 'fade', label: 'Fade' },
  { value: 'crimson_web', label: 'Crimson Web' },
  { value: 'gold', label: 'Gold' },
] as const

export const AUTO_BUY_WEARS = [
  { value: 'fn', label: 'Factory New' },
  { value: 'mw', label: 'Minimal Wear' },
  { value: 'ft', label: 'Field-Tested' },
  { value: 'ww', label: 'Well-Worn' },
  { value: 'bs', label: 'Battle-Scarred' },
] as const

export const AUTO_BUY_EDITIONS = [
  { value: 'normal', label: 'Normal' },
  { value: 'stattrak', label: 'StatTrak' },
  { value: 'souvenir', label: 'Souvenir' },
] as const

export const AUTO_BUY_MAX_RULES = 20
export const AUTO_BUY_MAX_QTY_PER_FILL = 1_000
export const AUTO_BUY_MAX_TOTAL_QTY = 1_000_000
export const AUTO_BUY_MAX_COOLDOWN_MINUTES = 10_080
export const AUTO_BUY_MAX_EXPIRY_HOURS = 720

export interface AutoBuyFormState {
  label: string
  enabled: boolean
  selectorMode: 'sku' | 'base'
  sku: string
  baseId: string
  targetLabel: string
  wear: string
  edition: string
  floatMin: string
  floatMax: string
  floatPercentilePercent: string
  patternTier: string
  phase: string
  minStickers: string
  maxStickers: string
  requiredStickerSku: string
  requiredStickerSlot: string
  certifiedOnly: boolean
  featuredOnly: boolean
  craftedOnly: boolean
  maxUnitPriceDollars: string
  minDiscountPercent: string
  maxQtyPerFill: string
  totalQty: string
  budgetDollars: string
  cooldownMinutes: string
  expiresHours: string
}

export const EMPTY_AUTO_BUY_FORM: AutoBuyFormState = {
  label: '',
  enabled: true,
  selectorMode: 'sku',
  sku: '',
  baseId: '',
  targetLabel: '',
  wear: '',
  edition: '',
  floatMin: '',
  floatMax: '',
  floatPercentilePercent: '',
  patternTier: '',
  phase: '',
  minStickers: '',
  maxStickers: '',
  requiredStickerSku: '',
  requiredStickerSlot: '',
  certifiedOnly: false,
  featuredOnly: false,
  craftedOnly: false,
  maxUnitPriceDollars: '',
  minDiscountPercent: '',
  maxQtyPerFill: '1',
  totalQty: '1',
  budgetDollars: '',
  cooldownMinutes: '0',
  expiresHours: '',
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed ? trimmed : null
}

function parseOptionalInt(raw: string): number | null | 'invalid' {
  const trimmed = raw.trim()
  if (!trimmed) {
    return null
  }
  if (!/^\d+$/.test(trimmed)) {
    return 'invalid'
  }
  const value = Number(trimmed)
  return Number.isSafeInteger(value) ? value : 'invalid'
}

function parseFloatMicro(raw: string): number | null | 'invalid' {
  const trimmed = raw.trim()
  if (!trimmed) {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value) || value < 0 || value > 1) {
    return 'invalid'
  }
  return Math.round(value * 1_000_000)
}

function parsePercentToBps(raw: string): number | null | 'invalid' {
  const trimmed = raw.trim()
  if (!trimmed) {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value) || value <= 0) {
    return 'invalid'
  }
  return Math.round(value * 100)
}

/** Builds a server request body from the form; returns a user-facing error when invalid. */
export function buildAutoBuyRequest(
  form: AutoBuyFormState,
  worldTimeMs: number,
): { request?: AutoBuyRuleRequest; error?: string } {
  const label = form.label.trim()
  if (!label) {
    return { error: 'Add a short rule label.' }
  }
  if (label.length > 80) {
    return { error: 'Rule label must be 80 characters or fewer.' }
  }
  const sku = form.selectorMode === 'sku' ? form.sku.trim() : ''
  const baseId = form.selectorMode === 'base' ? form.baseId.trim() : ''
  if (!sku && !baseId) {
    return { error: 'Choose a target SKU or base item.' }
  }
  const maxUnitPriceCents = parseUsdToCents(form.maxUnitPriceDollars)
  if (maxUnitPriceCents == null) {
    return { error: 'Enter a positive max unit price in USD.' }
  }
  const budgetCents = parseUsdToCents(form.budgetDollars)
  if (budgetCents == null) {
    return { error: 'Enter a positive total budget in USD.' }
  }
  const maxQtyPerFill = parseOptionalInt(form.maxQtyPerFill)
  if (maxQtyPerFill == null || maxQtyPerFill === 'invalid' || maxQtyPerFill < 1) {
    return { error: 'Max qty per fill must be a positive whole number.' }
  }
  if (maxQtyPerFill > AUTO_BUY_MAX_QTY_PER_FILL) {
    return { error: `Max qty per fill cannot exceed ${AUTO_BUY_MAX_QTY_PER_FILL}.` }
  }
  const totalQty = parseOptionalInt(form.totalQty)
  if (totalQty == null || totalQty === 'invalid' || totalQty < 1) {
    return { error: 'Total quantity must be a positive whole number.' }
  }
  if (totalQty > AUTO_BUY_MAX_TOTAL_QTY) {
    return { error: `Total quantity cannot exceed ${AUTO_BUY_MAX_TOTAL_QTY}.` }
  }
  if (maxQtyPerFill > totalQty) {
    return { error: 'Max qty per fill cannot exceed total quantity.' }
  }
  const cooldownMinutes = parseOptionalInt(form.cooldownMinutes)
  if (cooldownMinutes == null || cooldownMinutes === 'invalid' || cooldownMinutes < 0) {
    return { error: 'Cooldown must be zero or more whole minutes.' }
  }
  if (cooldownMinutes > AUTO_BUY_MAX_COOLDOWN_MINUTES) {
    return {
      error: `Cooldown cannot exceed ${AUTO_BUY_MAX_COOLDOWN_MINUTES} minutes.`,
    }
  }
  const floatMinMicro = parseFloatMicro(form.floatMin)
  const floatMaxMicro = parseFloatMicro(form.floatMax)
  if (floatMinMicro === 'invalid' || floatMaxMicro === 'invalid') {
    return { error: 'Float bounds must be decimals between 0 and 1.' }
  }
  if (
    floatMinMicro != null &&
    floatMaxMicro != null &&
    floatMinMicro > floatMaxMicro
  ) {
    return { error: 'Min float cannot exceed max float.' }
  }
  const floatPercentileMaxBps = parsePercentToBps(form.floatPercentilePercent)
  if (floatPercentileMaxBps === 'invalid') {
    return { error: 'Float percentile must be a positive percentage.' }
  }
  if (floatPercentileMaxBps != null && floatPercentileMaxBps > 10_000) {
    return { error: 'Float percentile cannot exceed 100%.' }
  }
  const minDiscountBps = parsePercentToBps(form.minDiscountPercent)
  if (minDiscountBps === 'invalid') {
    return { error: 'Min discount must be a positive percentage.' }
  }
  if (minDiscountBps != null && minDiscountBps > 9_000) {
    return { error: 'Min discount cannot exceed 90%.' }
  }
  const minStickers = parseOptionalInt(form.minStickers)
  const maxStickers = parseOptionalInt(form.maxStickers)
  if (minStickers === 'invalid' || maxStickers === 'invalid') {
    return { error: 'Sticker counts must be whole numbers.' }
  }
  if (minStickers != null && minStickers > 5) {
    return { error: 'Min stickers cannot exceed 5.' }
  }
  if (maxStickers != null && maxStickers > 5) {
    return { error: 'Max stickers cannot exceed 5.' }
  }
  if (minStickers != null && maxStickers != null && minStickers > maxStickers) {
    return { error: 'Min stickers cannot exceed max stickers.' }
  }
  const stickerSlot = parseOptionalInt(form.requiredStickerSlot)
  if (stickerSlot === 'invalid' || (stickerSlot != null && stickerSlot > 4)) {
    return { error: 'Sticker slot must be 0, 1, 2, 3 or 4.' }
  }
  let expiresAtMs: number | null = null
  const expiresTrimmed = form.expiresHours.trim()
  if (expiresTrimmed) {
    const hours = Number(expiresTrimmed)
    if (!Number.isFinite(hours) || hours <= 0) {
      return { error: 'Expiry hours must be a positive number.' }
    }
    if (hours > AUTO_BUY_MAX_EXPIRY_HOURS) {
      return { error: `Expiry cannot exceed ${AUTO_BUY_MAX_EXPIRY_HOURS} hours ahead.` }
    }
    expiresAtMs = worldTimeMs + Math.round(hours * 3_600_000)
  }
  const request: AutoBuyRuleRequest = {
    label,
    enabled: form.enabled,
    sku: emptyToNull(sku),
    base_id: emptyToNull(baseId),
    wear: emptyToNull(form.wear),
    edition: emptyToNull(form.edition),
    float_min_micro: floatMinMicro,
    float_max_micro: floatMaxMicro,
    float_percentile_max_bps: floatPercentileMaxBps,
    pattern_tier: emptyToNull(form.patternTier),
    phase: emptyToNull(form.phase),
    min_stickers: minStickers,
    max_stickers: maxStickers,
    required_sticker_sku: emptyToNull(form.requiredStickerSku),
    required_sticker_slot: stickerSlot,
    certified_only: form.certifiedOnly,
    featured_only: form.featuredOnly,
    crafted_only: form.craftedOnly,
    max_unit_price_cents: maxUnitPriceCents,
    min_discount_bps: minDiscountBps,
    max_qty_per_fill: maxQtyPerFill,
    total_qty: totalQty,
    budget_cents: budgetCents,
    cooldown_ms: cooldownMinutes * 60_000,
    expires_at_ms: expiresAtMs,
  }
  return { request }
}

function microToFloatInput(micro: number | null): string {
  if (micro == null) {
    return ''
  }
  return String(micro / 1_000_000)
}

/** Converts a stored rule into editable form state. */
export function ruleToAutoBuyForm(rule: AutoBuyRule, worldTimeMs: number): AutoBuyFormState {
  const expiresHours =
    rule.expires_at_ms == null
      ? ''
      : String(
          Math.max(
            0,
            Math.round(((rule.expires_at_ms - worldTimeMs) / 3_600_000) * 100) / 100,
          ),
        )
  return {
    label: rule.label,
    enabled: rule.enabled,
    selectorMode: rule.base_id ? 'base' : 'sku',
    sku: rule.sku ?? '',
    baseId: rule.base_id ?? '',
    targetLabel: rule.target_name ?? '',
    wear: rule.wear ?? '',
    edition: rule.edition ?? '',
    floatMin: microToFloatInput(rule.float_min_micro),
    floatMax: microToFloatInput(rule.float_max_micro),
    floatPercentilePercent:
      rule.float_percentile_max_bps != null
        ? String(rule.float_percentile_max_bps / 100)
        : '',
    patternTier: rule.pattern_tier ?? '',
    phase: rule.phase ?? '',
    minStickers: rule.min_stickers != null ? String(rule.min_stickers) : '',
    maxStickers: rule.max_stickers != null ? String(rule.max_stickers) : '',
    requiredStickerSku: rule.required_sticker_sku ?? '',
    requiredStickerSlot: rule.required_sticker_slot != null ? String(rule.required_sticker_slot) : '',
    certifiedOnly: rule.certified_only,
    featuredOnly: rule.featured_only,
    craftedOnly: rule.crafted_only,
    maxUnitPriceDollars: centsToInput(rule.max_unit_price_cents),
    minDiscountPercent:
      rule.min_discount_bps != null ? String(rule.min_discount_bps / 100) : '',
    maxQtyPerFill: String(rule.max_qty_per_fill),
    totalQty: String(rule.total_qty),
    budgetDollars: centsToInput(rule.budget_cents),
    cooldownMinutes: String(Math.round(rule.cooldown_ms / 60_000)),
    expiresHours,
  }
}

/** Human-readable status label for rule badges. */
export function autoBuyStatusLabel(status: string): string {
  switch (status) {
    case 'active':
      return 'Active'
    case 'paused':
      return 'Paused'
    case 'expired':
      return 'Expired'
    case 'filled':
      return 'Filled'
    case 'budget_exhausted':
      return 'Budget spent'
    default:
      return humanizeKey(status)
  }
}
