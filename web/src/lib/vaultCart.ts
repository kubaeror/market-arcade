/**
 * VAULT730 cart state model persisted per profile in localStorage.
 * Totals here are display snapshots only — every price, stock bound and
 * conflict decision is revalidated by `/api/vault/checkout/preview`.
 */

import type {
  CheckoutChange,
  CheckoutLineView,
  CheckoutPreviewResponse,
  CheckoutRequest,
} from '../api/types'

export interface VaultCartLine {
  id: string
  /** `bulk` is the quantity line kind for floatless unique SKU + qty purchases. */
  kind: 'instance' | 'stack' | 'bulk'
  sku: string
  instanceId: string | null
  qty: number
  name: string
  image: string
  rarityColor: string
  variantLine: string
  unitPriceCents: number
  stockLimit: number | null
  promoId: string | null
  /** Optional concrete Vault offer id + expected generation for stale guards. */
  offerId?: number | null
  expectedGeneration?: number | null
}

export interface AddStackInput {
  sku: string
  /** Quantity line kind; omit for regular stackable lines, `bulk` for floatless uniques. */
  kind?: 'stack' | 'bulk'
  name: string
  image: string
  rarityColor: string
  variantLine?: string
  unitPriceCents: number
  stockLimit?: number | null
  promoId?: string | null
  qty?: number
}

export interface AddInstanceInput {
  sku: string
  instanceId: string
  name: string
  image: string
  rarityColor: string
  variantLine?: string
  unitPriceCents: number
  promoId?: string | null
  offerId?: number | null
  expectedGeneration?: number | null
}

export function clampCartQty(qty: number, min: number, max: number): number {
  if (!Number.isFinite(qty)) {
    return min
  }
  const rounded = Math.round(qty)
  if (!Number.isFinite(max)) {
    return Math.max(min, rounded)
  }
  const safeMax = Math.max(min, Math.floor(max))
  return Math.min(safeMax, Math.max(min, rounded))
}

function newLineId(prefix: string): string {
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`
}

export function addStackLine(
  lines: VaultCartLine[],
  input: AddStackInput,
): VaultCartLine[] {
  const rawLimit =
    input.stockLimit != null && Number.isFinite(input.stockLimit)
      ? Math.floor(input.stockLimit)
      : null
  if (rawLimit != null && rawLimit <= 0) {
    return lines
  }
  const limit = rawLimit != null ? Math.max(1, rawLimit) : null
  const addQty = clampCartQty(input.qty ?? 1, 1, limit ?? Number.MAX_SAFE_INTEGER)
  const existingIndex = lines.findIndex(
    (line) => line.kind !== 'instance' && line.sku === input.sku,
  )
  if (existingIndex >= 0) {
    const existing = lines[existingIndex]
    const max = limit ?? existing.stockLimit ?? Number.MAX_SAFE_INTEGER
    const nextQty = clampCartQty(existing.qty + addQty, 1, max)
    const next = [...lines]
    next[existingIndex] = {
      ...existing,
      kind: input.kind ?? existing.kind,
      qty: nextQty,
      stockLimit: limit ?? existing.stockLimit,
    }
    return next
  }
  return [
    ...lines,
    {
      id: newLineId('vc'),
      kind: input.kind ?? 'stack',
      sku: input.sku,
      instanceId: null,
      qty: addQty,
      name: input.name,
      image: input.image,
      rarityColor: input.rarityColor,
      variantLine: input.variantLine ?? '',
      unitPriceCents: input.unitPriceCents,
      stockLimit: limit,
      promoId: input.promoId ?? null,
    },
  ]
}

export function addInstanceLine(
  lines: VaultCartLine[],
  input: AddInstanceInput,
): VaultCartLine[] {
  if (lines.some((line) => line.kind === 'instance' && line.instanceId === input.instanceId)) {
    return lines
  }
  return [
    ...lines,
    {
      id: newLineId('vi'),
      kind: 'instance',
      sku: input.sku,
      instanceId: input.instanceId,
      qty: 1,
      name: input.name,
      image: input.image,
      rarityColor: input.rarityColor,
      variantLine: input.variantLine ?? '',
      unitPriceCents: input.unitPriceCents,
      stockLimit: 1,
      promoId: input.promoId ?? null,
      offerId: input.offerId ?? null,
      expectedGeneration: input.expectedGeneration ?? null,
    },
  ]
}

export function updateCartLineQty(
  lines: VaultCartLine[],
  lineId: string,
  qty: number,
  availableOverride?: number | null,
): VaultCartLine[] {
  return lines.map((line) => {
    if (line.id !== lineId) {
      return line
    }
    if (line.kind === 'instance') {
      return { ...line, qty: 1 }
    }
    const maxCandidate = availableOverride ?? line.stockLimit
    const max =
      maxCandidate != null && Number.isFinite(maxCandidate)
        ? Math.max(1, Math.floor(maxCandidate))
        : Number.MAX_SAFE_INTEGER
    return { ...line, qty: clampCartQty(qty, 1, max) }
  })
}

export function removeCartLine(lines: VaultCartLine[], lineId: string): VaultCartLine[] {
  return lines.filter((line) => line.id !== lineId)
}

/** True for quantity cart/preview line kinds (`stack` and floatless `bulk`). */
export function isQuantityLineKind(kind: string): boolean {
  return kind === 'stack' || kind === 'bulk'
}

export function cartTotalUnits(lines: VaultCartLine[]): number {
  return lines.reduce((sum, line) => sum + line.qty, 0)
}

export function cartEstimatedTotalCents(lines: VaultCartLine[]): number {
  return lines.reduce((sum, line) => sum + line.unitPriceCents * line.qty, 0)
}

export function buildCheckoutRequest(
  lines: VaultCartLine[],
  options: { acceptChanged?: boolean; expectedTotalCents?: number | null } = {},
): CheckoutRequest {
  const expectedTotal =
    options.expectedTotalCents === undefined
      ? cartEstimatedTotalCents(lines)
      : options.expectedTotalCents
  return {
    items: lines.map((line) =>
      line.kind === 'instance'
        ? {
            instance_id: line.instanceId,
            qty: 1,
            expected_unit_price_cents: line.unitPriceCents,
            ...(line.offerId != null ? { offer_id: line.offerId } : {}),
            ...(line.expectedGeneration != null
              ? { expected_generation: line.expectedGeneration }
              : {}),
          }
        : {
            sku: line.sku,
            qty: line.qty,
            expected_unit_price_cents: line.unitPriceCents,
            ...(line.expectedGeneration != null
              ? { expected_generation: line.expectedGeneration }
              : {}),
          },
    ),
    expected_total_cents: expectedTotal,
    accept_changed: options.acceptChanged ?? false,
  }
}

/** True when the server preview expects an explicit confirmation before checkout. */
export function previewNeedsConflictReview(preview: CheckoutPreviewResponse | null): boolean {
  if (!preview) {
    return false
  }
  return (
    preview.requires_confirmation ||
    preview.total_changed ||
    preview.changed_lines.length > 0 ||
    !preview.all_available
  )
}

export function remainingAfterCents(balanceCents: number, totalCents: number): number {
  return balanceCents - totalCents
}

export function normalizeStoredCart(input: unknown): VaultCartLine[] {
  if (!Array.isArray(input)) {
    return []
  }
  const lines: VaultCartLine[] = []
  for (const raw of input) {
    if (!raw || typeof raw !== 'object') {
      continue
    }
    const record = raw as Partial<VaultCartLine>
    const kind =
      record.kind === 'stack' || record.kind === 'bulk' || record.kind === 'instance'
        ? record.kind
        : null
    if (
      kind == null ||
      typeof record.sku !== 'string' ||
      typeof record.name !== 'string' ||
      typeof record.unitPriceCents !== 'number'
    ) {
      continue
    }
    if (kind === 'instance' && typeof record.instanceId !== 'string') {
      continue
    }
    lines.push({
      id: typeof record.id === 'string' ? record.id : newLineId('vc'),
      kind,
      sku: record.sku,
      instanceId: kind === 'instance' ? (record.instanceId ?? null) : null,
      qty:
        kind === 'instance'
          ? 1
          : clampCartQty(record.qty ?? 1, 1, record.stockLimit ?? Number.MAX_SAFE_INTEGER),
      name: record.name,
      image: typeof record.image === 'string' ? record.image : '',
      rarityColor: typeof record.rarityColor === 'string' ? record.rarityColor : '#8b8b8b',
      variantLine: typeof record.variantLine === 'string' ? record.variantLine : '',
      unitPriceCents: record.unitPriceCents,
      stockLimit: typeof record.stockLimit === 'number' ? record.stockLimit : null,
      promoId: typeof record.promoId === 'string' ? record.promoId : null,
      ...(typeof record.offerId === 'number' ? { offerId: record.offerId } : {}),
      ...(typeof record.expectedGeneration === 'number'
        ? { expectedGeneration: record.expectedGeneration }
        : {}),
    })
  }
  return lines
}

export interface BuyNowLineInput {
  sku: string
  instanceId?: string | null
  qty: number
  unitPriceCents: number
  offerId?: number | null
  expectedGeneration?: number | null
}

/** Builds an atomic one- or multi-line buy-now checkout request. */
export function buildBuyNowLinesRequest(
  lines: BuyNowLineInput[],
  options: { acceptChanged?: boolean; expectedTotalCents?: number | null } = {},
): CheckoutRequest {
  const items = lines.map((line) => {
    const lineQty = line.instanceId ? 1 : Math.max(1, line.qty)
    return line.instanceId
      ? {
          instance_id: line.instanceId,
          qty: 1,
          expected_unit_price_cents: line.unitPriceCents,
          ...(line.offerId != null ? { offer_id: line.offerId } : {}),
          ...(line.expectedGeneration != null
            ? { expected_generation: line.expectedGeneration }
            : {}),
        }
      : {
          sku: line.sku,
          qty: lineQty,
          expected_unit_price_cents: line.unitPriceCents,
          ...(line.expectedGeneration != null
            ? { expected_generation: line.expectedGeneration }
            : {}),
        }
  })
  const defaultTotal = lines.reduce(
    (sum, line) => sum + line.unitPriceCents * (line.instanceId ? 1 : Math.max(1, line.qty)),
    0,
  )
  const expectedTotal =
    options.expectedTotalCents === undefined ? defaultTotal : options.expectedTotalCents
  return {
    items,
    expected_total_cents: expectedTotal,
    accept_changed: options.acceptChanged ?? false,
  }
}

/** Builds the single-line checkout request used by quick-buy and Buy now. */
export function buildBuyNowRequest(
  line: BuyNowLineInput,
  options: { acceptChanged?: boolean; expectedTotalCents?: number | null } = {},
): CheckoutRequest {
  return buildBuyNowLinesRequest([line], options)
}

/**
 * Signature of everything in the cart that affects a checkout request.
 * A preview may only be confirmed while its request signature matches this.
 */
export function checkoutLinesSignature(lines: VaultCartLine[]): string {
  return JSON.stringify(
    lines.map((line) => ({
      id: line.id,
      kind: line.kind,
      sku: line.sku,
      instanceId: line.instanceId,
      qty: line.qty,
      unitPriceCents: line.unitPriceCents,
    })),
  )
}

/** Stable identity key shared by cart lines and server preview/changed lines. */
export function cartLinePreviewKey(line: {
  kind: string
  sku: string
  instanceId?: string | null
}): string {
  return line.kind === 'instance' ? `instance:${line.instanceId ?? ''}` : `stack:${line.sku}`
}

/**
 * Quantity preview lines match cart quantity lines by SKU regardless of
 * `stack` vs `bulk` kind or whether the row came from a legacy stored cart.
 */
export function previewLineKey(line: {
  kind?: string
  instance_id: string | null
  sku: string
}): string {
  return line.instance_id ? `instance:${line.instance_id}` : `stack:${line.sku}`
}

export interface CartPreviewMatch {
  line: CheckoutLineView | undefined
  change: CheckoutChange | undefined
}

/**
 * Matches current cart lines to a server preview by stable key (instance id
 * or stack SKU) instead of positional index, so a removed/reordered line can
 * never inherit another line's quote or conflict message.
 */
export function matchCartLinesToPreview(
  lines: VaultCartLine[],
  preview: CheckoutPreviewResponse | null,
): Map<string, CartPreviewMatch> {
  const matches = new Map<string, CartPreviewMatch>()
  if (!preview) {
    for (const line of lines) {
      matches.set(line.id, { line: undefined, change: undefined })
    }
    return matches
  }
  const lineByKey = new Map<string, CheckoutLineView>()
  const indexToKey = new Map<number, string>()
  for (const previewLine of preview.lines) {
    const key = previewLineKey(previewLine)
    indexToKey.set(previewLine.index, key)
    if (!lineByKey.has(key)) {
      lineByKey.set(key, previewLine)
    }
  }
  const changeByKey = new Map<string, CheckoutChange>()
  for (const change of preview.changed_lines) {
    const key = change.instance_id
      ? `instance:${change.instance_id}`
      : change.sku
        ? `stack:${change.sku}`
        : indexToKey.get(change.index)
    if (key && !changeByKey.has(key)) {
      changeByKey.set(key, change)
    }
  }
  for (const line of lines) {
    const key = cartLinePreviewKey(line)
    matches.set(line.id, {
      line: lineByKey.get(key),
      change: changeByKey.get(key),
    })
  }
  return matches
}
