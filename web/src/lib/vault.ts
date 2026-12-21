/** Display-only helpers for VAULT730 storefront, intake and sell flows. */

import type { IntakeState } from '../api/types'

export type IntakeTone = 'profit' | 'warn' | 'loss' | 'info' | 'gold'

export interface IntakeMeta {
  label: string
  shortLabel: string
  description: string
  tone: IntakeTone
}

const INTAKE_META: Record<string, IntakeMeta> = {
  open: {
    label: 'Open',
    shortLabel: 'Open',
    description:
      'Vault is buying normally: stock is below the soft cap, the category is within limits and your quota is active.',
    tone: 'profit',
  },
  limited: {
    label: 'Limited',
    shortLabel: 'Limited',
    description:
      'Vault is near its soft cap or category limit — buyback quotes step down and intake may be reduced.',
    tone: 'warn',
  },
  full: {
    label: 'Full — not buying',
    shortLabel: 'Full',
    description:
      'Vault is at its hard cap or category limit and is not buying this item at any price right now. Try selling on the Market, a bundle lot, or watch it for reopening.',
    tone: 'loss',
  },
  reopening: {
    label: 'Reopening',
    shortLabel: 'Reopening',
    description:
      'Stock fell below the resume threshold and Vault is cautiously buying again with a reduced quota.',
    tone: 'info',
  },
}

export function intakeMeta(state: string | null | undefined): IntakeMeta {
  if (state && INTAKE_META[state]) {
    return INTAKE_META[state]
  }
  return {
    label: 'Unknown',
    shortLabel: 'Unknown',
    description: 'Intake state is not available for this item.',
    tone: 'gold',
  }
}

export function intakeLabel(state: string | null | undefined): string {
  return intakeMeta(state).label
}

/** True when either the SKU or its category blocks Vault buyback. */
export function isBuybackBlocked(
  skuState: IntakeState | string | null | undefined,
  categoryState?: IntakeState | string | null,
): boolean {
  return skuState === 'full' || categoryState === 'full'
}

export function buybackBlockedReason(
  skuState: IntakeState | string | null | undefined,
  categoryState?: IntakeState | string | null,
): string | null {
  if (skuState === 'full' && categoryState === 'full') {
    return 'Vault intake is FULL for this SKU and its category — not buying right now.'
  }
  if (skuState === 'full') {
    return 'Vault intake is FULL for this SKU — not buying right now.'
  }
  if (categoryState === 'full') {
    return 'Vault intake is FULL for this category — not buying right now.'
  }
  return null
}

export function isLimitedIntake(
  skuState: IntakeState | string | null | undefined,
  categoryState?: IntakeState | string | null,
): boolean {
  return skuState === 'limited' || skuState === 'reopening' || categoryState === 'limited'
}

/** Remaining quota units in the rolling window (presentation only). */
export function quotaRemainingUnits(quota: {
  used_units: number
  limit_units: number
}): number {
  return Math.max(0, quota.limit_units - quota.used_units)
}

export function quotaRemainingValueCents(quota: {
  used_value_cents: number
  limit_value_cents: number
}): number {
  return Math.max(0, quota.limit_value_cents - quota.used_value_cents)
}

export function promotionProgress(soldQty: number, limitQty: number): number {
  if (!Number.isFinite(limitQty) || limitQty <= 0) {
    return 0
  }
  return Math.min(100, Math.max(0, Math.round((soldQty / limitQty) * 100)))
}

export function certificateTierLabel(tier: string | null | undefined): string {
  switch (tier) {
    case 'verified':
      return 'Curator Verified'
    case 'choice':
      return 'Curator Choice'
    case 'masterwork':
      return 'Masterwork'
    default:
      return tier ? tier.charAt(0).toUpperCase() + tier.slice(1) : 'Certified'
  }
}

/** Normalized trade-up float preview (micro 0..1_000_000 -> percent string). */
export function formatNormalizedFloatPercent(micro: number | null | undefined): string {
  if (micro == null || !Number.isFinite(micro)) {
    return '—'
  }
  return `${(micro / 10_000).toFixed(2)}%`
}
