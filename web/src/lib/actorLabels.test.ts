import { describe, expect, it } from 'vitest'

import type { LotView } from '../api/types'
import {
  actorDisplayName,
  buildActorNameMap,
  lotTitle,
  profileDisplayName,
  shortRef,
} from './actorLabels'

describe('actor display names', () => {
  const names = buildActorNameMap([
    { id: 'p_0001', name: 'Alice', kind: 'profile' },
    { id: 'contact_mara_voss', name: 'Mara Voss', kind: 'contact' },
    { id: 'bot_whale', name: 'Whale Bot', kind: 'bot' },
  ])

  it('resolves self, profiles, contacts and firm bots', () => {
    expect(actorDisplayName('p_0001', { meId: 'p_0001', names })).toBe('You')
    expect(actorDisplayName('profile_p_0001', { meId: 'p_0001', names })).toBe('You')
    expect(profileDisplayName('p_0001', { names })).toBe('Alice')
    expect(profileDisplayName('profile_p_0001', { names })).toBe('Alice')
    expect(actorDisplayName('p_0001', { names: buildActorNameMap([
      { id: 'p_0001', name: 'Alice', kind: 'profile' },
      { id: 'p_0002', name: 'Bob', kind: 'profile' },
    ]) })).toBe('Alice')
    expect(actorDisplayName('p_0002', {
      names: buildActorNameMap([{ id: 'p_0002', name: 'Bob', kind: 'profile' }]),
    })).toBe('Bob')
    expect(actorDisplayName('contact_mara_voss', { names })).toBe('Mara Voss')
    expect(actorDisplayName('bot_whale', { names })).toBe('Whale Bot')
  })

  it('never returns raw ids and keeps house/role fallbacks', () => {
    expect(actorDisplayName('p_9999', { names })).toBe('Trader')
    expect(profileDisplayName('p_9999', { names })).toBe('Trader')
    expect(actorDisplayName('bot_unknown_firm', { names })).toBe('Firm desk')
    expect(actorDisplayName('vault_retail')).toBe('VAULT730 Store')
    expect(actorDisplayName('vault_trade_desk')).toBe('VAULT730 Trade Desk')
    expect(actorDisplayName('')).toBe('—')
    expect(actorDisplayName('p_9999', { names })).not.toContain('p_9999')
  })

  it('formats compact secondary references', () => {
    expect(shortRef('xoff_000007')).toBe('#000007')
    expect(shortRef('wfill_000001')).toBe('#000001')
    expect(shortRef('inst_abcdef123456')).toBe('#abcdef12')
    expect(shortRef('')).toBe('—')
  })
})

describe('lotTitle', () => {
  const base = {
    id: 'lot_123',
    kind: 'collector_auction',
    title: '',
    items: [],
    item_count: 0,
    created_at_ms: Date.UTC(2026, 0, 12, 12, 0),
  } as Pick<LotView, 'id' | 'kind' | 'title'> & {
    items: Array<{ sku: string; qty?: number; fvm_cents?: number }>
    item_count: number
    created_at_ms: number
  }

  it('prefers an explicit non-id title', () => {
    expect(lotTitle({ ...base, title: 'Grail auction' })).toBe('Grail auction')
  })

  it('derives readable titles for untitled lots without raw lot ids', () => {
    const bundle = lotTitle({
      ...base,
      id: 'bundle_bot_0001',
      kind: 'bundle_buy_now',
      items: [
        { sku: 'skin-ak47-redline_ft_normal', qty: 1, fvm_cents: 1_500 },
        { sku: 'sticker-34_stack', qty: 2, fvm_cents: 100 },
      ],
      item_count: 2,
    })
    expect(bundle).toContain('bundle')
    expect(bundle).not.toContain('bundle_bot_0001')

    const auction = lotTitle({ ...base, item_count: 4 })
    expect(auction).toBe('Collector auction · 4 positions')

    const liquidation = lotTitle({ ...base, kind: 'liquidation' })
    expect(liquidation).toBe('Liquidation lot · 12 Jan')
  })
})
