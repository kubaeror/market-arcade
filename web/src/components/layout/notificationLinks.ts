/** Deep links into the destination that owns each notification kind. */
export function deepLinkFor(kind: string): { to: string; label: string } {
  const value = kind.toLowerCase()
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

