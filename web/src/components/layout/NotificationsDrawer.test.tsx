import { describe, expect, it } from 'vitest'

import { deepLinkFor, notificationTabFor } from './NotificationsDrawer'

describe('notification deep links', () => {
  it('classifies trade lock expiries explicitly under Orders', () => {
    expect(notificationTabFor('trade_lock_expired')).toBe('orders')
    expect(notificationTabFor('offer_received')).toBe('orders')
    expect(notificationTabFor('market_fill')).toBe('orders')
    expect(notificationTabFor('promo_started')).toBe('market')
    expect(notificationTabFor('unknown_kind')).toBe('other')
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
    expect(deepLinkFor('news_headline')).toEqual({ to: '/news', label: 'Open Newsroom' })
    expect(deepLinkFor('unknown_kind')).toEqual({ to: '/portfolio', label: 'Open portfolio' })
  })
})
