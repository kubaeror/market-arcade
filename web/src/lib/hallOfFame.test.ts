import { describe, expect, it } from 'vitest'

import type { HallCollectorEntry, HallCraftEntry, HallFloatEntry, HallOwner } from '../api/types'
import { ALL_PAGE_SHORTCUTS, PRIMARY_NAV } from '../components/layout/nav'
import {
  collectorProfilePath,
  collectorTitleNames,
  craftComboLabels,
  floatBadgeLabels,
  floatPercentileLabel,
  formatMuseumFloatMicro,
  hallBoardCounts,
  isHallEmpty,
  marketItemPath,
  museumFloatDisplay,
  ownerInitials,
  ownerProfilePath,
  ownerRoleLabel,
  shortInstanceRef,
} from './hallOfFame'
import { PRIMARY_PREFETCH_PATHS, pageKeyForPath } from './routePrefetch'

const profileOwner: HallOwner = {
  kind: 'profile',
  handle: 'Alice',
  profile_id: 'p_1',
  avatar_initials: 'AL',
  avatar_color: '#2e5d8f',
  archetype: null,
}

const botOwner: HallOwner = {
  kind: 'bot',
  handle: 'Collector Fund Bot',
  profile_id: null,
  avatar_initials: null,
  avatar_color: null,
  archetype: 'collector_fund',
}

const venueOwner: HallOwner = {
  kind: 'venue',
  handle: 'VAULT730 Trade Desk',
  profile_id: null,
  avatar_initials: null,
  avatar_color: null,
  archetype: 'trade_desk',
}

describe('hallOfFame helpers', () => {
  it('maps public owner links and labels without trusting non-profile owners', () => {
    expect(ownerProfilePath(profileOwner)).toBe('/office/public/p_1')
    expect(ownerProfilePath({ ...profileOwner, profile_id: 'p 1/x' })).toBe('/office/public/p%201%2Fx')
    expect(ownerProfilePath({ ...profileOwner, profile_id: null })).toBeNull()
    expect(ownerProfilePath(botOwner)).toBeNull()
    expect(ownerProfilePath(venueOwner)).toBeNull()
    expect(collectorProfilePath({ profile_id: 'p 2' })).toBe('/office/public/p%202')
    expect(ownerRoleLabel(profileOwner)).toBe('Trader')
    expect(ownerRoleLabel(botOwner)).toBe('Bot · Collector fund')
    expect(ownerRoleLabel(venueOwner)).toBe('Venue desk')
    expect(ownerRoleLabel({ ...venueOwner, archetype: 'contact' })).toBe('Venue partner')
    expect(ownerInitials(profileOwner, 'Fallback')).toBe('AL')
    expect(ownerInitials(botOwner, 'Collector Fund Bot')).toBe('CF')
    expect(ownerInitials({ ...venueOwner, handle: '' }, '')).toBe('?')
    expect(marketItemPath('skin-a/b')).toBe('/market/skin-a%2Fb')
  })

  it('maps float badges, percentile labels and craft combo labels', () => {
    expect(floatBadgeLabels(['min_float', 'top_0_01_pct', 'top_0_1_pct', 'custom_badge'])).toEqual([
      'Min float',
      'Top 0.01% of range',
      'Top 0.1% of range',
      'Custom badge',
    ])
    expect(floatPercentileLabel(0)).toBe('Top 0% of range')
    expect(floatPercentileLabel(10)).toBe('Top 0.1% of range')
    expect(floatPercentileLabel(77)).toBe('Top 0.77% of range')
    expect(floatPercentileLabel(12_345)).toBe('Top 100% of range')
    expect(floatPercentileLabel(Number.NaN)).toBe('Top 0% of range')
    expect(craftComboLabels({ four_sticker_combo: true, full_set_bonus: true })).toEqual([
      '4-sticker combo',
      'Full-set bonus',
    ])
    expect(craftComboLabels({ four_sticker_combo: false, full_set_bonus: false })).toEqual([])
    expect(collectorTitleNames([{ id: 't1', name: 'Whale', kind: 'achievement' }])).toEqual(['Whale'])
  })

  it('formats museum floats with 6 decimals and short instance refs', () => {
    expect(formatMuseumFloatMicro(60_009)).toBe('0.060009')
    expect(formatMuseumFloatMicro(43)).toBe('0.000043')
    expect(formatMuseumFloatMicro(null)).toBe('—')
    expect(formatMuseumFloatMicro(Number.NaN)).toBe('—')
    expect(shortInstanceRef('inst_1')).toBe('inst_1')
    expect(shortInstanceRef('inst_000000000043')).toBe('…00000043')
    expect(shortInstanceRef('inst_000000000044')).toBe('…00000044')
    expect(shortInstanceRef('  ')).toBe('—')
  })

  it('project museum float display and suppresses floatless/absent-bound rows', () => {
    const entry = {
      float_micro: 60_009,
      min_float_micro: 60_000,
      max_float_micro: 200_000,
      float_percentile_bps: 1,
      float_tier: 'top_0_01_pct',
      badges: ['top_0_01_pct'],
    }
    expect(museumFloatDisplay(entry)).toEqual({
      hasFloat: true,
      floatLabel: '0.060009',
      rangeLabel: '0.060000 – 0.200000',
      percentileBps: 1,
      percentileLabel: 'Top 0.01% of range',
      badges: ['top_0_01_pct'],
      tier: 'top_0_01_pct',
    })
    for (const floatless of [
      { ...entry, floatless: true },
      { ...entry, float_micro: null },
      { ...entry, min_float_micro: null },
      { ...entry, max_float_micro: null },
    ]) {
      expect(museumFloatDisplay(floatless)).toEqual({
        hasFloat: false,
        floatLabel: '—',
        rangeLabel: '—',
        percentileBps: null,
        percentileLabel: null,
        badges: [],
        tier: null,
      })
    }
  })

  it('detects empty boards and counts cards', () => {
    const empty = { float_museum: [], top_crafts: [], top_collectors: [] }
    expect(hallBoardCounts(empty)).toEqual({ float_museum: 0, top_crafts: 0, top_collectors: 0 })
    expect(isHallEmpty(empty)).toBe(true)
    const floats = [{ id: 'f' }] as unknown as HallFloatEntry[]
    const crafts = [{ id: 'c' }] as unknown as HallCraftEntry[]
    const collectors = [{ id: 'p' }] as unknown as HallCollectorEntry[]
    expect(hallBoardCounts({ float_museum: floats, top_crafts: crafts, top_collectors: collectors })).toEqual({
      float_museum: 1,
      top_crafts: 1,
      top_collectors: 1,
    })
    expect(isHallEmpty({ float_museum: floats, top_crafts: [], top_collectors: [] })).toBe(false)
  })

  it('wires navigation, command palette shortcuts and route prefetching', () => {
    expect(PRIMARY_NAV.some((item) => item.label === 'Hall of Fame' && item.to === '/hall-of-fame')).toBe(true)
    expect(ALL_PAGE_SHORTCUTS.some((item) => item.to === '/hall-of-fame')).toBe(true)
    expect(pageKeyForPath('/hall-of-fame')).toBe('hallOfFame')
    expect(pageKeyForPath('/hall-of-fame/')).toBe('hallOfFame')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/hall-of-fame')
  })
})
