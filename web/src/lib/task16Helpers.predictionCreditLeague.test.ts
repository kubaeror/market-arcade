import { describe, expect, it } from 'vitest'

import type {
  InventoryItem,
  LeaderboardItem,
  RivalryLedgerEntry,
} from '../api/types'
import {
  formatLtvPercent,
  ltvGaugePercent,
  ltvTone,
  creditErrorGuidance,
  creditGaugeMarkers,
  collateralRequestFromItems,
  eligibleCollateralItems,
} from './credit'
import {
  capitalConditionLabel,
  capitalConditionTone,
  formatDrawdownBps,
  leaderboardFilterItems,
  leagueStatusTone,
  rivalrySummary,
  uniqueArchetypes,
} from './league'
import {
  formatSharesMicro,
  formatPredictionPercent,
  predictionBuyPayoff,
  predictionOutcomeLabel,
  predictionSellProceeds,
  predictionStatusTone,
} from './predictions'
import { rates } from './task16Helpers.testSupport'

describe('prediction helpers', () => {
  it('formats micro-shares and prediction percentages', () => {
    expect(formatSharesMicro(1_500_000)).toBe('1.5')
    expect(formatSharesMicro(12_345_678)).toBe('12.35')
    expect(formatSharesMicro(999_999)).toBe('1')
    expect(formatPredictionPercent(62)).toBe('62%')
    expect(predictionStatusTone('closed')).toBe('warn')
    expect(predictionOutcomeLabel('void', null)).toContain('configured payout')
    expect(predictionOutcomeLabel('void', null, 50)).toContain('50¢')
  })

  it('computes buy scenario payoff from server preview values', () => {
    const payoff = predictionBuyPayoff({
      market_id: 'm1',
      side: 'yes',
      action: 'buy',
      amount_cents: 500,
      shares_micro: 800_000,
      avg_price_cents: 62,
      fee_cents: 5,
      total_debit_cents: 505,
      net_credit_cents: 0,
      new_price_yes_cents: 64,
      max_payout_cents: 800,
      balance_after_cents: 9_495,
      position_cost_after_cents: 505,
      cap_cents: 100_000,
    })
    expect(payoff.costCents).toBe(505)
    expect(payoff.maxPayoutCents).toBe(800)
    expect(payoff.profitIfWinCents).toBe(295)
    expect(payoff.lossIfLoseCents).toBe(-505)
    expect(
      predictionSellProceeds({
        market_id: 'm1',
        side: 'yes',
        action: 'sell',
        amount_cents: 0,
        shares_micro: 500_000,
        avg_price_cents: 60,
        fee_cents: 3,
        total_debit_cents: 0,
        net_credit_cents: 297,
        new_price_yes_cents: 59,
        max_payout_cents: 0,
        balance_after_cents: 10_000,
        position_cost_after_cents: 0,
        cap_cents: 100_000,
      }),
    ).toBe(297)
  })
})

describe('credit helpers', () => {
  it('formats LTV and classifies thresholds', () => {
    expect(formatLtvPercent(4200)).toBe('42.0%')
    expect(formatLtvPercent(null)).toBe('—')
    expect(ltvTone(4200, rates)).toBe('safe')
    expect(ltvTone(6500, rates)).toBe('warn')
    expect(ltvTone(8000, rates)).toBe('danger')
    expect(ltvGaugePercent(12_000)).toBe(100)
    expect(ltvGaugePercent(-100)).toBe(0)
    const markers = creditGaugeMarkers(rates)
    expect(markers.map((marker) => marker.id)).toEqual(['max', 'margin', 'liquidation'])
    expect(markers[0].positionPercent).toBe(50)
    expect(markers[2].positionPercent).toBe(80)
  })

  it('maps structured errors to user guidance', () => {
    expect(creditErrorGuidance('collateral_locked').title).toMatch(/locked/i)
    expect(creditErrorGuidance('ltv_exceeded', { ltv_bps: 6200, max_ltv_bps: 5000 }).guidance).toContain('62.0%')
    expect(creditErrorGuidance('ltv_exceeded', { max_ltv_bps: 5000 }).guidance).toContain('50.0%')
    expect(creditErrorGuidance('margin_grace_active').guidance).toMatch(/grace/i)
    expect(creditErrorGuidance('house_credit_budget_exceeded', { available_cents: 250 }).guidance).toContain('$2.50')
    expect(creditErrorGuidance('unknown_code').title).toMatch(/failed/i)
  })

  it('filters eligible collateral items', () => {
    const base: InventoryItem = {
      kind: 'instance',
      id: 'inst_1',
      instance_id: 'inst_1',
      stack_id: null,
      sku: 'sku',
      base_id: 'base',
      name: 'Item',
      base_name: 'Item',
      image: 'x.png',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rare',
      rarity_name: 'Rare',
      rarity_color: '#fff',
      collection: null,
      collection_name: null,
      qty: 1,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      pattern_label: null,
      pattern_tier: null,
      stickers: [],
      locked: false,
      lock_kind: null,
      unlock_at_ms: null,
      escrow_order_id: null,
      status: 'available',
      cost_basis_cents: 100,
      unit_cost_cents: 100,
      value_cents: 100,
      unit_value_cents: 100,
      pnl_cents: 0,
      acquired_at_ms: 0,
      source: 'market',
      locker_id: null,
      effective_locker_id: null,
      tags: [],
      provenance_eligible: false,
    }
    const pledged: InventoryItem = { ...base, id: 'inst_2' }
    const locked: InventoryItem = { ...base, id: 'inst_3', locked: true }
    const listed: InventoryItem = { ...base, id: 'inst_4', status: 'listed', escrow_order_id: 'ord_1' }
    const marketLocked: InventoryItem = {
      ...base,
      id: 'inst_market',
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    const vaultLocked: InventoryItem = {
      ...base,
      id: 'inst_vault',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    const eligible = eligibleCollateralItems(
      [base, pledged, locked, listed, marketLocked, vaultLocked],
      ['inst_2'],
    )
    expect(eligible.map((item) => item.id)).toEqual(['inst_1', 'inst_market'])
    const key = { ...base, id: 'inst_key', sku: 'key-cs20_stack', tradable: false }
    expect(eligibleCollateralItems([base, key], []).map((item) => item.id)).toEqual(['inst_1'])
    expect(collateralRequestFromItems([base, key])).toEqual({
      instance_ids: ['inst_1'],
      stacks: [],
    })
  })
})

describe('league helpers', () => {
  const items: LeaderboardItem[] = [
    {
      rank: 1,
      participant_id: 'p_1',
      participant_type: 'profile',
      name: 'Alice',
      initials: 'A',
      avatar_color: '#fff',
      archetype: null,
      difficulty: 'standard',
      division_id: 'silver',
      titles: [],
      net_worth_cents: 100_000,
      change_7d_cents: 500,
      week_score_cents: null,
      external_inflow_cents: 70_000,
    },
    {
      rank: 2,
      participant_id: 'firm_whale',
      participant_type: 'bot',
      name: 'Maelstrom Capital',
      initials: 'MC',
      avatar_color: '#000',
      archetype: 'whale',
      difficulty: null,
      division_id: 'silver',
      titles: ['Corner King'],
      net_worth_cents: 900_000,
      change_7d_cents: -200,
      week_score_cents: 100,
      external_inflow_cents: 0,
    },
  ]

  it('labels capital conditions and statuses', () => {
    expect(capitalConditionLabel('deep')).toBe('Deep')
    expect(capitalConditionLabel('stretching')).toBe('Stretching')
    expect(capitalConditionLabel('thin')).toBe('Thin')
    expect(capitalConditionTone('stretching')).toBe('warn')
    expect(formatDrawdownBps(1250)).toBe('12.5%')
    expect(leagueStatusTone('inactive')).toBe('neutral')
    expect(leagueStatusTone('promoted')).toBe('profit')
  })

  it('filters leaderboard by type and archetype', () => {
    expect(leaderboardFilterItems(items, 'all', 'all')).toHaveLength(2)
    expect(leaderboardFilterItems(items, 'profiles', 'all').map((i) => i.participant_id)).toEqual(['p_1'])
    expect(leaderboardFilterItems(items, 'bots', 'whale')).toHaveLength(1)
    expect(leaderboardFilterItems(items, 'bots', 'unboxer')).toHaveLength(0)
    expect(uniqueArchetypes(items)).toEqual(['whale'])
  })

  it('summarizes rivalry ledger from server stats', () => {
    const ledger: RivalryLedgerEntry = {
      rival_id: 'firm_whale',
      shared_skus: ['sku_a'],
      profile_volume_cents: 50_000,
      rival_volume_cents: 80_000,
      profile_public_pnl_cents: 4_000,
      rival_public_pnl_cents: 1_000,
      profile_auction_wins: 1,
      rival_auction_wins: 0,
      profile_wanted_posts: 0,
      rival_wanted_posts: 1,
      first_shared_move: 'profile',
      rivalry_score: 40,
      rivalry_label: 'Fierce',
      challenges_played: 3,
      challenges_won: 2,
    }
    const summary = rivalrySummary(ledger)
    expect(summary.leader).toBe('profile')
    expect(summary.contests).toBe(3)
    expect(summary.profileWins).toBe(2)
    expect(summary.rivalWins).toBe(1)
    expect(summary.pnlEdgeCents).toBe(3_000)
  })
})
