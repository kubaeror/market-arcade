import { describe, expect, it } from 'vitest'

import type { ExchangeOffer, QuietDeal } from '../api/types'
import {
  countOfferUnits,
  exchangePreviewDecisionMeta,
  isIncomingOffer,
  isOfferOpen,
  offerCanAccept,
  offerCanCounter,
  offerExpiryDuration,
  offerStatusMeta,
  partnerKindLabel,
  partnerModelMeta,
} from './exchange'
import {
  auctionTimeState,
  fallbackMinIncrementCents,
  lotDiscountBps,
  lotFvmTotalCents,
  lotKindLabel,
  minNextBidCents,
} from './lots'
import {
  exposureBand,
  exposureDeltaLabel,
  leakRiskIndicator,
  leakTierLabel,
  quietArchetypeLabel,
  quietDealCanAccept,
  quietDealNeedsAnswer,
  quietDecisionMeta,
  quietPctLabel,
} from './quiet'
import {
  formatWantedCriteria,
  wantedMatchesLabel,
  wantedProgressPct,
  wantedStatusTone,
} from './wanted'

function offer(overrides: Partial<ExchangeOffer> = {}): ExchangeOffer {
  return {
    id: 'xoff_000001',
    profile_id: 'p_001',
    partner_id: 'trade_desk',
    partner_actor: 'house_trade_desk',
    model: 'trade_desk',
    initiator: 'profile',
    status: 'pending',
    profile_gives_instances: [],
    profile_gives_stacks: [],
    profile_receives_instances: [],
    profile_receives_stacks: [],
    profile_topup_cents: 0,
    partner_topup_cents: 0,
    commission_bps: 300,
    commission_cents: 0,
    profile_gives_value_cents: 0,
    partner_gives_value_cents: 0,
    message: '',
    decline_reason: null,
    counter_profile_topup_cents: null,
    counter_of: null,
    created_at_ms: 1_000,
    expires_at_ms: 1_000 + 3_725_000,
    settlement: null,
    ...overrides,
  }
}

function deal(overrides: Partial<QuietDeal> = {}): QuietDeal {
  return {
    id: 'qdeal_000001',
    serial: 1,
    profile_id: 'p_001',
    counterparty_id: 'qc_1',
    label: 'Q-A1',
    archetype: 'impatient_fund',
    initiator: 'counterparty',
    status: 'pending_profile',
    indication_id: null,
    give_instances: [],
    give_stacks: [],
    receive_instances: [],
    receive_stacks: [],
    give_pct_bps: 10_000,
    receive_pct_bps: 10_000,
    profile_topup_cents: 0,
    counterparty_topup_cents: 0,
    counter_profile_topup_cents: null,
    give_fvm_cents: 0,
    receive_fvm_cents: 0,
    give_value_cents: 0,
    receive_value_cents: 0,
    cut_bps: 400,
    cut_cents: 0,
    expires_at_ms: 100_000,
    created_at_ms: 10_000,
    message: null,
    decline_reason: null,
    escrow: null,
    settlement: null,
    ...overrides,
  }
}

describe('exchange helpers', () => {
  it('classifies local-profile incoming offers and open states', () => {
    const incoming = offer({
      partner_id: 'profile_p_001',
      profile_id: 'p_002',
      profile_gives_value_cents: 500,
      partner_gives_value_cents: 700,
    })
    expect(isIncomingOffer(incoming, 'p_001')).toBe(true)
    expect(isOfferOpen(incoming)).toBe(true)
    expect(offerCanAccept(incoming, 'p_001')).toBe(true)
    const outgoing = offer({ profile_id: 'p_001', partner_id: 'trade_desk' })
    expect(isIncomingOffer(outgoing, 'p_001')).toBe(false)
    expect(offerCanAccept(outgoing, 'p_001')).toBe(false)
    expect(offerCanCounter(outgoing, 'p_001')).toBe(true)
    const closed = offer({ status: 'declined' })
    expect(isOfferOpen(closed)).toBe(false)
    expect(offerCanCounter(closed, 'p_001')).toBe(false)
  })

  it('formats offer expiry countdown as zero-padded or expired-ready time', () => {
    expect(offerExpiryDuration(3_725_000, 0)).toBe('01:02:05')
    expect(offerExpiryDuration(500, 1_000)).toBe('00:00')
  })

  it('maps partner models, statuses and preview decisions', () => {
    expect(partnerModelMeta('collector').label).toBe('Collector')
    expect(partnerKindLabel('trade_desk')).toBe('House desk')
    expect(offerStatusMeta('countered').tone).toBe('gold')
    expect(offerStatusMeta('unknown').label).toBe('unknown')
    expect(exchangePreviewDecisionMeta('accept').tone).toBe('profit')
    expect(exchangePreviewDecisionMeta('counter').label).toContain('counter')
    expect(exchangePreviewDecisionMeta('decline').tone).toBe('loss')
    expect(exchangePreviewDecisionMeta('manual').label).toBe('Manual review')
  })

  it('counts offer units across instances and stacks', () => {
    expect(countOfferUnits(['i1', 'i2'], [{ qty: 3 }, { qty: 4 }])).toBe(9)
  })
})

describe('wanted board helpers', () => {
  it('formats criteria chips with wear, edition, float and provenance', () => {
    const chips = formatWantedCriteria({
      sku: 'skin-ak47-redline_ft_normal',
      wear: 'ft',
      edition: 'stattrak',
      float_min_micro: 100_000,
      float_max_micro: 250_000,
      pattern_tier: 'ruby',
      min_stickers: 2,
      certified_only: true,
      featured_only: true,
    })
    expect(chips[0]).toContain('SKU:')
    expect(chips).toContain('Wear: Field-Tested')
    expect(chips).toContain('Edition: StatTrak™')
    expect(chips).toContain('Float: 0.1000–0.2500')
    expect(chips).toContain('Pattern: ruby')
    expect(chips).toContain('≥ 2 stickers')
    expect(chips).toContain('Certified only')
    expect(chips).toContain('Featured only')
    expect(chips.join(' ')).not.toContain('Sticker-crafted')
  })

  it('uses base id, singular sticker, crafted flag and empty fallback', () => {
    expect(formatWantedCriteria({ base_id: 'base-1', min_stickers: 1, crafted_only: true })[0]).toContain('Base:')
    expect(formatWantedCriteria({ base_id: 'base-1', min_stickers: 1 })).toContain('≥ 1 sticker')
    expect(formatWantedCriteria({ crafted_only: true })).toContain('Sticker-crafted')
    expect(formatWantedCriteria({})).toEqual(['Any matching variant'])
  })

  it('computes progress, match labels and status tones', () => {
    expect(wantedProgressPct({ quantity: 10, filled_units: 3 })).toBe(30)
    expect(wantedProgressPct({ quantity: 0, filled_units: 0 })).toBe(0)
    expect(wantedMatchesLabel({ match_units: 0, remaining: 5 })).toContain('No matching')
    expect(wantedMatchesLabel({ match_units: 7, remaining: 5 })).toBe('You can fulfill 5 units now')
    expect(wantedMatchesLabel({ match_units: 1, remaining: 5 })).toBe('You can fulfill 1 unit now')
    expect(wantedStatusTone('filled')).toBe('profit')
    expect(wantedStatusTone('expired')).toBe('outline')
  })
})

describe('lot house helpers', () => {
  it('computes auction countdowns and ending-soon state', () => {
    const soon = auctionTimeState(10_000_000 + 120_000, 10_000_000)
    expect(soon.ended).toBe(false)
    expect(soon.endingSoon).toBe(true)
    expect(soon.label).toBe('02:00')
    const later = auctionTimeState(10_000_000 + 3_600_000, 10_000_000)
    expect(later.endingSoon).toBe(false)
    expect(later.label).toBe('01:00:00')
    const ended = auctionTimeState(10_000_000, 10_000_001)
    expect(ended.ended).toBe(true)
    expect(ended.label).toBe('Ended')
  })

  it('computes minimum next bid and fallback increment', () => {
    expect(fallbackMinIncrementCents(1_000)).toBe(50)
    expect(fallbackMinIncrementCents(5_000)).toBe(100)
    expect(
      minNextBidCents({
        status: 'live',
        bid_count: 0,
        start_price_cents: 2_500,
        min_increment_cents: 50,
        current_price_cents: 2_500,
        min_next_bid_cents: null,
      }),
    ).toBe(2_500)
    expect(
      minNextBidCents({
        status: 'live',
        bid_count: 2,
        start_price_cents: 2_500,
        min_increment_cents: 120,
        current_price_cents: 4_800,
        min_next_bid_cents: null,
      }),
    ).toBe(4_920)
    expect(
      minNextBidCents({
        status: 'live',
        bid_count: 2,
        start_price_cents: 2_500,
        min_increment_cents: 120,
        current_price_cents: 4_800,
        min_next_bid_cents: 5_000,
      }),
    ).toBe(5_000)
    expect(
      minNextBidCents({
        status: 'settled',
        bid_count: 2,
        start_price_cents: 2_500,
        min_increment_cents: 120,
        current_price_cents: 4_800,
        min_next_bid_cents: null,
      }),
    ).toBe(4_800)
  })

  it('sums server line FVM and calculates discount', () => {
    const items = [
      { kind: 'stack', instance_id: null, sku: 's1', qty: 5, fvm_cents: 500 },
      { kind: 'instance', instance_id: 'i1', sku: 'u1', qty: 1, fvm_cents: 1_500 },
    ]
    expect(lotFvmTotalCents(items)).toBe(2_000)
    expect(lotDiscountBps(1_600, 2_000)).toBe(2_000)
    expect(lotDiscountBps(null, 2_000)).toBeNull()
    expect(lotDiscountBps(1_600, 0)).toBeNull()
    expect(lotKindLabel('bundle_buy_now')).toBe('Bundle lot')
  })
})

describe('quiet desk helpers', () => {
  it('maps exposure bands and cooling-off thresholds', () => {
    expect(exposureBand(0).label).toBe('Low profile')
    expect(exposureBand(50, 85).label).toBe('Whale watch')
    expect(exposureBand(80, 85).label).toBe('Expose risk')
    expect(exposureBand(85, 85).label).toBe('Cooling-off')
    expect(exposureBand(85, 85).tone).toBe('loss')
  })

  it('maps leak chance to risk indicators and tier labels', () => {
    expect(leakRiskIndicator(50)).toMatchObject({ label: 'Minimal', percentLabel: '0.50%' })
    expect(leakRiskIndicator(200)).toMatchObject({ label: 'Low', percentLabel: '2.0%' })
    expect(leakRiskIndicator(800).label).toBe('Moderate')
    expect(leakRiskIndicator(2_000).label).toBe('Elevated')
    expect(leakRiskIndicator(3_000).label).toBe('Severe')
    expect(leakTierLabel('whale_watch')).toBe('Whale Watch')
    expect(leakTierLabel(null)).toBe('—')
  })

  it('formats quiet percentages, archetypes, decisions and exposure delta', () => {
    expect(quietPctLabel(10_250)).toBe('102.5% FVM')
    expect(quietPctLabel(9_800)).toBe('98% FVM')
    expect(quietArchetypeLabel('rebalancing_desk')).toBe('Rebalancing desk')
    expect(quietDecisionMeta('accept').tone).toBe('profit')
    expect(quietDecisionMeta('counter').tone).toBe('gold')
    expect(exposureDeltaLabel(20, 27)).toBe('+7 exposure')
    expect(exposureDeltaLabel(20, 20)).toBe('No exposure change')
  })

  it('determines when a Quiet deal needs an answer or can be accepted', () => {
    const needsAnswer = deal()
    expect(quietDealNeedsAnswer(needsAnswer, 'p_001')).toBe(true)
    expect(quietDealCanAccept(needsAnswer, 'p_001')).toBe(true)
    expect(quietDealCanAccept(needsAnswer, 'p_002')).toBe(false)
    const countered = deal({ initiator: 'profile', status: 'countered' })
    expect(quietDealNeedsAnswer(countered, 'p_001')).toBe(false)
    expect(quietDealCanAccept(countered, 'p_001')).toBe(true)
    const mine = deal({ initiator: 'profile', status: 'pending_partner' })
    expect(quietDealCanAccept(mine, 'p_001')).toBe(false)
  })
})
