import { describe, expect, it } from 'vitest'

import { deepLinkFor, notificationTabFor } from './notificationLinks'

const GAME_KINDS = [
  'game_watchlist_match',
  'game_wanted_match',
  'game_case_open',
  'game_upgrade_win',
  'game_upgrade_loss',
  'game_battle_win',
  'game_battle_loss',
] as const

describe('notification deep links', () => {
  it('classifies trade lock expiries explicitly under Orders', () => {
    expect(notificationTabFor('trade_lock_expired')).toBe('orders')
    expect(notificationTabFor('offer_received')).toBe('orders')
    expect(notificationTabFor('market_fill')).toBe('orders')
    expect(notificationTabFor('promo_started')).toBe('alerts')
    expect(notificationTabFor('unknown_kind')).toBe('other')
  })

  it('routes every game notification kind to game history under alerts before generic branches', () => {
    for (const kind of GAME_KINDS) {
      expect(deepLinkFor(kind)).toEqual({ to: '/games/history', label: 'Open game history' })
      expect(notificationTabFor(kind)).toBe('alerts')
    }
    expect(notificationTabFor('game_wanted_match')).not.toBe('orders')
    expect(deepLinkFor('game_watchlist_match').to).not.toBe('/vault')
    expect(deepLinkFor('game_wanted_match').to).not.toBe('/exchange')
    expect(notificationTabFor('game_unknown_kind')).toBe('alerts')
    expect(deepLinkFor('game_unknown_kind')).toEqual({
      to: '/games/history',
      label: 'Open game history',
    })
  })

  it('routes progression claim notifications to Arcade Pass instead of game history', () => {
    expect(deepLinkFor('game_progression_claim')).toEqual({
      to: '/games/progression',
      label: 'Open Arcade Pass',
    })
    expect(deepLinkFor('game_progression_claim').to).not.toBe('/games/history')
    expect(notificationTabFor('game_progression_claim')).toBe('alerts')
    // Other game notifications keep their history link/label.
    expect(deepLinkFor('game_case_open')).toEqual({
      to: '/games/history',
      label: 'Open game history',
    })
  })

  it('keeps non-game watchlist and wanted links unchanged', () => {
    expect(deepLinkFor('watchlist_price_alert')).toEqual({
      to: '/vault',
      label: 'Open VAULT730',
    })
    expect(deepLinkFor('watchlist_target_alert')).toEqual({
      to: '/market',
      label: 'Open Market',
    })
    expect(deepLinkFor('wanted_match')).toEqual({ to: '/exchange', label: 'Open Exchange' })
    expect(notificationTabFor('watchlist_price_alert')).toBe('alerts')
    expect(notificationTabFor('wanted_match')).toBe('orders')
  })

  it('maps notification kinds to their owning destinations consistently', () => {
    expect(deepLinkFor('credit_margin_call')).toEqual({ to: '/credit', label: 'Open Credit' })
    expect(deepLinkFor('prediction_resolved')).toEqual({ to: '/predictions', label: 'Open Predictions' })
    expect(deepLinkFor('office_visited')).toEqual({ to: '/office', label: 'Open Office' })
    expect(deepLinkFor('league_week_ended')).toEqual({ to: '/portfolio?tab=league', label: 'Open League' })
    expect(deepLinkFor('rival_challenge')).toEqual({ to: '/portfolio?tab=rivals', label: 'Open Rivals' })
    expect(deepLinkFor('gazette_published')).toEqual({ to: '/news?tab=gazette', label: 'Read Gazette' })
    expect(deepLinkFor('armory_rotation')).toEqual({ to: '/armory', label: 'Open Armory' })
    expect(deepLinkFor('quest_completed')).toEqual({ to: '/quests', label: 'Open quests' })
    expect(deepLinkFor('offer_received')).toEqual({ to: '/exchange', label: 'Open Exchange' })
    expect(deepLinkFor('promo_started')).toEqual({ to: '/vault', label: 'Open VAULT730' })
    expect(deepLinkFor('market_fill')).toEqual({ to: '/market', label: 'Open Market' })
    expect(deepLinkFor('trade_lock_expired')).toEqual({ to: '/trade', label: 'Open Trade' })
    expect(deepLinkFor('trade_lock_expired', 'both')).toEqual({ to: '/trade', label: 'Open Trade' })
    expect(deepLinkFor('trade_lock_expired', 'non_market')).toEqual({
      to: '/trade',
      label: 'Open Trade',
    })
    expect(deepLinkFor('trade_lock_expired', 'market')).toEqual({
      to: '/market',
      label: 'Open Market',
    })
    expect(deepLinkFor('news_headline')).toEqual({ to: '/news', label: 'Open Newsroom' })
    expect(deepLinkFor('unknown_kind')).toEqual({ to: '/portfolio', label: 'Open portfolio' })
  })
})
