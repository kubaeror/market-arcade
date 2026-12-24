import { describe, expect, it } from 'vitest'

import {
  basketLegStatusLabel,
  categoryLabel,
  certificateTierLabel,
  checkoutReasonLabel,
  difficultyLabel,
  editionLabel,
  fulfillmentStatusLabel,
  intakeStateLabel,
  lotBidStatusLabel,
  lotKindLabel,
  lotStatusLabel,
  orderKindLabel,
  orderStatusLabel,
  patternTierLabel,
  printRoleLabel,
  rarityLabel,
  resolveKindLabel,
  venueLabel,
  wantedStatusLabel,
  wearLabel,
} from './enumLabels'

describe('shared enum label maps', () => {
  it('maps wear, edition, rarity and pattern tiers to player labels', () => {
    expect(wearLabel('fn')).toBe('Factory New')
    expect(editionLabel('stattrak')).toBe('StatTrak™')
    expect(rarityLabel('rarity_mythical_weapon')).toBe('Restricted')
    expect(patternTierLabel('crimson_web')).toBe('Crimson Web')
    expect(patternTierLabel('gold')).toBe('Gold')
  })

  it('never leaks raw snake_case for known statuses and falls back to words', () => {
    expect(intakeStateLabel('reopening')).toBe('Reopening')
    expect(lotStatusLabel('unsold')).toBe('Unsold')
    expect(lotKindLabel('bundle_buy_now')).toBe('Bundle lot')
    expect(lotBidStatusLabel('outbid')).toBe('Outbid')
    expect(wantedStatusLabel('cancelled')).toBe('Cancelled')
    expect(orderStatusLabel('partially_filled')).toBe('Partially filled')
    expect(orderKindLabel('iceberg')).toBe('Iceberg')
    expect(basketLegStatusLabel('executed')).toBe('Executed')
    expect(fulfillmentStatusLabel('partial')).toBe('Partially filled')
    expect(checkoutReasonLabel('stock_exhausted')).toBe('Stock sold out')
    expect(checkoutReasonLabel('total_changed')).toBe('Order total changed')
    expect(printRoleLabel('seller')).toBe('Sold')
    expect(difficultyLabel('casual')).toBe('Casual')
    expect(certificateTierLabel('verified')).toBe('Curator Verified')
    expect(categoryLabel('cases_capsules')).toBe('Cases & Capsules')
    expect(resolveKindLabel('category_intake_state')).toBe('Category intake state')
    expect(resolveKindLabel('reference_price_above')).toBe('Reference price threshold')
    expect(resolveKindLabel('world_state')).toBe('World state')
    expect(venueLabel('vault_retail')).toBe('VAULT')
    expect(venueLabel('vault_buyback')).toBe('BUYBACK')
    expect(lotStatusLabel('some_new_status')).toBe('Some new status')
  })
})
