/** Deep links into the destination that owns each notification kind. */
export function deepLinkFor(
  kind: string,
  lockScope?: string | null,
): { to: string; label: string } {
  const value = kind.toLowerCase()
  // Progression claims open the Arcade Pass; watchlist/wanted matches, case
  // opens, upgrader and battle results belong to game history. These branches
  // must win over the generic watchlist/wanted/offer branches below.
  if (value === 'game_progression_claim') {
    return { to: '/games/progression', label: 'Open Arcade Pass' }
  }
  if (value.startsWith('game_')) {
    return { to: '/games/history', label: 'Open game history' }
  }
  if (value.includes('auction_ending') || value.includes('liquidation_ending')) {
    return { to: '/exchange?tab=lots', label: 'Open Lot House' }
  }
  if (value.includes('exchange_offer')) {
    return { to: '/exchange?tab=offers', label: 'Open Exchange' }
  }
  if (value.includes('event_started') || value.includes('boom_started') || value.includes('boom_bust')) {
    return { to: '/news?tab=calendar', label: 'Open Calendar' }
  }
  if (value.includes('daily_streak')) {
    return { to: '/quests', label: 'Open daily contracts' }
  }
  if (value.includes('target_alert') || value === 'price_alert') {
    return { to: '/market', label: 'Open Market' }
  }
  if (value === 'watchlist_price_alert') {
    return { to: '/vault', label: 'Open VAULT730' }
  }
  if (value.includes('credit') || value.includes('margin') || value.includes('loan') || value.includes('collateral') || value.includes('liquidation')) {
    return { to: '/credit', label: 'Open Credit' }
  }
  if (value.includes('prediction')) {
    return { to: '/predictions', label: 'Open Predictions' }
  }
  if (value.includes('office') || value.includes('guestbook')) {
    return { to: '/office', label: 'Open Office' }
  }
  if (value.includes('league')) {
    return { to: '/portfolio?tab=league', label: 'Open League' }
  }
  if (value.includes('rival') || value.includes('challenge')) {
    return { to: '/portfolio?tab=rivals', label: 'Open Rivals' }
  }
  if (value.includes('gazette')) {
    return { to: '/news?tab=gazette', label: 'Read Gazette' }
  }
  if (value.includes('wire')) {
    return { to: '/news?tab=wires', label: 'Open Wires' }
  }
  if (value.includes('armory')) {
    return { to: '/armory', label: 'Open Armory' }
  }
  if (value.includes('quest') || value.includes('contract') || value.includes('job')) {
    return { to: '/quests', label: 'Open quests' }
  }
  if (value.includes('offer') || value.includes('wanted') || value.includes('quiet') || value.includes('lot')) {
    return { to: '/exchange', label: 'Open Exchange' }
  }
  if (value.includes('code')) {
    return { to: '/portfolio?tab=overview', label: 'View portfolio' }
  }
  if (value.includes('watchlist') || value.includes('promo') || value.includes('vault')) {
    return { to: '/vault', label: 'Open VAULT730' }
  }
  if (value.includes('trade_lock')) {
    if ((lockScope ?? '').toLowerCase() === 'market') {
      return { to: '/market', label: 'Open Market' }
    }
    return { to: '/trade', label: 'Open Trade' }
  }
  if (value.includes('market') || value.includes('order') || value.includes('trade') || value.includes('fill')) {
    return { to: '/market', label: 'Open Market' }
  }
  if (value.includes('news') || value.includes('headline') || value.includes('article')) {
    return { to: '/news', label: 'Open Newsroom' }
  }
  return { to: '/portfolio', label: 'Open portfolio' }
}

export type NotificationFilterTab =
  | 'all'
  | 'alerts'
  | 'orders'
  | 'portfolio'
  | 'quests'
  | 'market'
  | 'other'

/** Maps a notification kind to its filter tab (exported for tests). */
export function notificationTabFor(kind: string): Exclude<NotificationFilterTab, 'all'> {
  const value = kind.toLowerCase()
  // Every game-kind notification is filtered under Alerts, never Orders/Other;
  // checked early so game_wanted_match/game_watchlist_match cannot fall into
  // the generic wanted/watchlist rules below.
  if (value.startsWith('game_')) {
    return 'alerts'
  }
  if (value.includes('trade_lock')) {
    // Trade-lock expiries are trade-offer lifecycle events, so they live in
    // Orders even though their deep link opens the Trade workspace.
    return 'orders'
  }
  if (
    value.includes('watchlist') ||
    value.includes('price_alert') ||
    value.includes('target_alert') ||
    value.includes('auction_ending') ||
    value.includes('liquidation_ending') ||
    value.includes('event_started') ||
    value.includes('boom_started') ||
    value.includes('boom_bust') ||
    value.includes('daily_streak') ||
    value.includes('promo_started') ||
    value.includes('exchange_offer')
  ) {
    return 'alerts'
  }
  if (
    value.includes('rival') ||
    value.includes('challenge') ||
    value.includes('league') ||
    value.includes('credit') ||
    value.includes('margin') ||
    value.includes('loan') ||
    value.includes('collateral') ||
    value.includes('liquidation') ||
    value.includes('prediction') ||
    value.includes('office') ||
    value.includes('guestbook')
  ) {
    return 'portfolio'
  }
  if (value.includes('quest') || value.includes('armory')) {
    return 'quests'
  }
  if (value.includes('offer') || value.includes('wanted') || value.includes('quiet') || value.includes('lot')) {
    return 'orders'
  }
  if (value.includes('market') || value.includes('trade') || value.includes('fill') || value.includes('order')) {
    return 'orders'
  }
  if (
    value.includes('vault') ||
    value.includes('promo') ||
    value.includes('code') ||
    value.includes('news') ||
    value.includes('gazette') ||
    value.includes('wire') ||
    value.includes('watchlist')
  ) {
    return 'market'
  }
  return 'other'
}
