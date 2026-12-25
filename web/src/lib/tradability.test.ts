import { describe, expect, it } from 'vitest'

import {
  NON_TRADABLE_ERROR_MESSAGE,
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  filterTradableItems,
  isItemNonTradable,
  isItemTradable,
} from './tradability'

describe('tradability helpers', () => {
  it('treats missing or undefined tradable flags as tradable for fixture compatibility', () => {
    expect(isItemTradable({})).toBe(true)
    expect(isItemTradable({ tradable: undefined })).toBe(true)
    expect(isItemTradable({ tradable: true })).toBe(true)
    expect(isItemTradable(null)).toBe(true)
    expect(isItemTradable(undefined)).toBe(true)
    expect(isItemNonTradable({})).toBe(false)
  })

  it('treats explicit tradable: false as non-tradable with labels and reason', () => {
    const key = { tradable: false }
    expect(isItemTradable(key)).toBe(false)
    expect(isItemNonTradable(key)).toBe(true)
    expect(isItemTradable({})).toBe(true)
    expect(NOT_TRADABLE_LABEL).toBe('Not tradable')
    expect(NON_TRADABLE_REASON).toMatch(/not tradable/i)
  })

  it('filters non-tradable items while preserving order and tradable entries', () => {
    const items = [
      { id: 'a', tradable: true },
      { id: 'b', tradable: false },
      { id: 'c' },
      { id: 'd', tradable: undefined },
    ]
    expect(filterTradableItems(items).map((item) => item.id)).toEqual(['a', 'c', 'd'])
  })

  it('documents the shared user-facing copy for item_not_tradable', () => {
    expect(NON_TRADABLE_ERROR_MESSAGE).toMatch(/not tradable/i)
    expect(NON_TRADABLE_ERROR_MESSAGE).toMatch(/keys, collectibles and souvenir-only stickers/i)
    expect(NON_TRADABLE_REASON).toMatch(/keys, collectibles and souvenir-only stickers/i)
  })
})
