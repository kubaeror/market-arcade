import { describe, expect, it } from 'vitest'

import {
  INELIGIBLE_STICKER_REASON,
  stickerIneligibleReason,
  stickerSlotsAllowed,
  stickerSlotsFree,
} from './stickerSlots'

describe('sticker slot eligibility helpers', () => {
  it('uses server sticker_slots when present and falls back to weapon category', () => {
    expect(stickerSlotsAllowed({ sticker_slots: 5, category: 'rifles' })).toBe(5)
    expect(stickerSlotsAllowed({ sticker_slots: 0, category: 'knives' })).toBe(0)
    expect(stickerSlotsAllowed({ category: 'pistols' })).toBe(5)
    expect(stickerSlotsAllowed({ category: 'smgs' })).toBe(5)
    expect(stickerSlotsAllowed({ category: 'heavy' })).toBe(5)
    expect(stickerSlotsAllowed({ category: 'equipment' })).toBe(5)
    expect(stickerSlotsAllowed({ category: 'knives' })).toBe(0)
    expect(stickerSlotsAllowed({ category: 'gloves' })).toBe(0)
    expect(stickerSlotsAllowed({ category: 'agents' })).toBe(0)
    expect(stickerSlotsAllowed({ category: 'stickers' })).toBe(0)
  })

  it('computes free slots from server sticker_slots_free or sticker count', () => {
    expect(stickerSlotsFree({ sticker_slots: 5, sticker_slots_free: 2, stickers: [{}] })).toBe(2)
    expect(stickerSlotsFree({ sticker_slots: 5, stickers: [{}, {}] })).toBe(3)
    expect(stickerSlotsFree({ sticker_slots: 0, sticker_slots_free: 0, stickers: [{}] })).toBe(0)
  })

  it('returns the ineligible reason only for zero-slot targets', () => {
    expect(stickerIneligibleReason({ sticker_slots: 5, category: 'rifles' })).toBeNull()
    expect(stickerIneligibleReason({ category: 'equipment' })).toBeNull()
    expect(stickerIneligibleReason({ sticker_slots: 0, category: 'knives' })).toBe(
      INELIGIBLE_STICKER_REASON,
    )
    expect(stickerIneligibleReason({ sticker_slots: 0, category: 'gloves' })).toBe(
      'Knives, gloves and agents cannot hold stickers',
    )
    expect(stickerIneligibleReason({ sticker_slots: 0, category: 'agents' })).toBe(
      'Knives, gloves and agents cannot hold stickers',
    )
    expect(stickerIneligibleReason({ sticker_slots: 0, category: 'stickers' })).toBe(
      'Only weapon skins can hold stickers',
    )
  })
})
