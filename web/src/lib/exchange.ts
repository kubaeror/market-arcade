/** Exchange display helpers: partner models, offer directions and status copy. */

import type { ExchangeOffer, PartnerModel } from '../api/types'
import { formatCountdown } from './format'

export interface ModelMeta {
  label: string
  blurb: string
}

export const PARTNER_MODEL_META: Record<string, ModelMeta> = {
  trade_desk: {
    label: 'House Trade Desk',
    blurb: 'Fair-value pricing with a house spread; always open for offers.',
  },
  collector: {
    label: 'Collector',
    blurb: 'Pays premiums for rare variants, patterns, stickers and crafts.',
  },
  flipper: {
    label: 'Flipper',
    blurb: 'Buys at a discount to resell near fair value — expects margin.',
  },
  sniper: {
    label: 'Sniper',
    blurb: 'Deepest discount model; only bites on clear bargains.',
  },
  whale: {
    label: 'Whale',
    blurb: 'Trades size near fair value to build or close blocks.',
  },
  fair_value: {
    label: 'Fair value',
    blurb: 'Balanced valuation based on fair market value.',
  },
  generic: {
    label: 'Contact desk',
    blurb: 'Contact specific valuation with a modest margin.',
  },
  profile: {
    label: 'Local profile',
    blurb: 'Another trader — offers wait in their inbox for manual acceptance.',
  },
}

export function partnerModelMeta(model: PartnerModel | string): ModelMeta {
  return (
    PARTNER_MODEL_META[model] ?? {
      label: String(model).replace(/_/g, ' '),
      blurb: 'Directional partner valuation model.',
    }
  )
}

export function partnerKindLabel(kind: string): string {
  switch (kind) {
    case 'trade_desk':
      return 'House desk'
    case 'contact':
      return 'Contact'
    case 'bot':
      return 'Firm desk'
    case 'profile':
      return 'Local profile'
    default:
      return kind.replace(/_/g, ' ')
  }
}


export interface OfferStatusMeta {
  label: string
  tone: 'neutral' | 'gold' | 'cyan' | 'profit' | 'loss' | 'warn' | 'info' | 'outline'
}

export const OFFER_STATUS_META: Record<string, OfferStatusMeta> = {
  pending: { label: 'Pending', tone: 'info' },
  accepted: { label: 'Accepted', tone: 'profit' },
  countered: { label: 'Countered', tone: 'gold' },
  declined: { label: 'Declined', tone: 'loss' },
  cancelled: { label: 'Cancelled', tone: 'neutral' },
  expired: { label: 'Expired', tone: 'outline' },
}

export function offerStatusMeta(status: string): OfferStatusMeta {
  return OFFER_STATUS_META[status] ?? { label: status, tone: 'neutral' }
}

/** Mirrors the server inbox classification for the active profile. */
export function isIncomingOffer(offer: ExchangeOffer, profileId: string): boolean {
  if (offer.partner_id === `profile_${profileId}`) {
    return true
  }
  return offer.initiator === 'partner' && offer.profile_id === profileId
}

export function isOfferOpen(offer: ExchangeOffer): boolean {
  return offer.status === 'pending' || offer.status === 'countered'
}

export function offerExpiryDuration(expiresAtMs: number, nowMs: number): string {
  return formatCountdown(Math.max(0, expiresAtMs - nowMs))
}

export function offerCanAccept(offer: ExchangeOffer, profileId: string): boolean {
  if (offer.status === 'countered') {
    return offer.profile_id === profileId
  }
  return offer.status === 'pending' && isIncomingOffer(offer, profileId)
}

export function offerCanCounter(offer: ExchangeOffer, profileId: string): boolean {
  return offerCanAccept(offer, profileId) || (offer.status === 'pending' && offer.profile_id === profileId)
}

export function exchangePreviewDecisionMeta(decision: string): {
  label: string
  tone: 'profit' | 'gold' | 'loss' | 'info'
  note: string
} {
  switch (decision) {
    case 'accept':
      return {
        label: 'Partner will accept',
        tone: 'profit',
        note: 'Sending this offer settles it immediately.',
      }
    case 'counter':
      return {
        label: 'Partner will counter',
        tone: 'gold',
        note: 'The partner will ask for an adjusted Vault top-up.',
      }
    case 'decline':
      return {
        label: 'Partner will decline',
        tone: 'loss',
        note: 'Improve the terms before sending.',
      }
    default:
      return {
        label: 'Manual review',
        tone: 'info',
        note: 'The other profile reviews this offer in their inbox.',
      }
  }
}

/** Human summary of item positions in an offer's give/receive sides. */
export function countOfferUnits(instances: string[], stacks: Array<{ qty: number }>): number {
  return instances.length + stacks.reduce((total, line) => total + line.qty, 0)
}
