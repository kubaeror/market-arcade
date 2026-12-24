import { describe, expect, it } from 'vitest'

import type { HallCollectorEntry, HallCraftEntry, HallFloatEntry, HallOwner } from '../api/types'
import { ALL_PAGE_SHORTCUTS, PRIMARY_NAV } from '../components/layout/nav'
import {
  collectorProfilePath,
  collectorTitleNames,
  craftComboLabels,
  floatBadgeLabels,
  floatPercentileLabel,
  hallBoardCounts,
  isHallEmpty,
  marketItemPath,
  ownerInitials,
  ownerProfilePath,
  ownerRoleLabel,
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
      'Top 0.01% float',
      'Top 0.1% float',
      'Custom badge',
    ])
    expect(floatPercentileLabel(0)).toBe('Top 0%')
    expect(floatPercentileLabel(10)).toBe('Top 0.1%')
    expect(floatPercentileLabel(77)).toBe('Top 0.77%')
    expect(floatPercentileLabel(12_345)).toBe('Top 100%')
    expect(floatPercentileLabel(Number.NaN)).toBe('Top 0%')
    expect(craftComboLabels({ four_sticker_combo: true, full_set_bonus: true })).toEqual([
      '4-sticker combo',
      'Full-set bonus',
    ])
    expect(craftComboLabels({ four_sticker_combo: false, full_set_bonus: false })).toEqual([])
    expect(collectorTitleNames([{ id: 't1', name: 'Whale', kind: 'achievement' }])).toEqual(['Whale'])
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
