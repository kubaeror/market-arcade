import { describe, expect, it } from 'vitest'

import { AUTO_FILE_SOURCES, conditionSummary } from './autoFile'
import { sourceLabel } from './inventory'

describe('auto-file condition summaries', () => {
  it('renders human labels, usd formatting and source names without raw keys', () => {
    const summary = conditionSummary({
      category: 'cases_capsules',
      container_type: 'sticker_capsule',
      rarity: 'rarity_mythical_weapon',
      collection: 'collection-set-community-13',
      min_value_cents: 123_456,
      source: 'trade_up',
      armory: false,
    })
    expect(summary).toContain('Category Cases & Capsules')
    expect(summary).toContain('Container Sticker Capsule')
    expect(summary).toContain('Rarity Restricted')
    expect(summary).toContain('Collection The Gamma Collection')
    expect(summary).toContain('Unit FVM ≥ $1,234.56')
    expect(summary).toContain('Source Trade-Up')
    expect(summary).toContain('Non-Armory acquisitions')
    expect(summary).not.toMatch(/rarity_|collection-set-|trade_up|cases_capsules/)
  })

  it('maps every auto-file source option to a player-facing label', () => {
    for (const source of AUTO_FILE_SOURCES) {
      const label = sourceLabel(source)
      expect(label.trim().length).toBeGreaterThan(0)
      expect(label).not.toContain('_')
      expect(label).not.toBe(source)
    }
  })
})
