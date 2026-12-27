import { describe, expect, it } from 'vitest'

import { ApiError } from '../api/client'
import {
  isStaleStickerScrapeError,
  stickerScrapeErrorMessage,
} from './stickerScrapeErrors'

const context = {
  entry: {
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    sku: 'skin-ak-redline_ft_normal',
    base_id: 'skin-ak-redline',
  },
  stickerSku: 'sticker-banana_stack',
  slot: 0,
}

describe('stickerScrapeErrorMessage', () => {
  it.each([
    {
      code: 'invalid_sticker_scrape',
      message: 'invalid sticker scrape: no applied sticker in slot 0',
      expected: /Sticker \| Banana is no longer in slot 1 of AK-47 \| Redline/,
      forbidden: /inst_|slot 0|sticker-banana_stack/,
    },
    {
      code: 'invalid_sticker_craft',
      message: 'invalid sticker craft: instance is escrowed in an order',
      expected: /AK-47 \| Redline cannot have stickers changed right now/,
      forbidden: /inst_|slot 0/,
    },
    {
      code: 'invalid_sticker_craft',
      message: 'invalid sticker craft: knives, gloves and agents cannot hold stickers',
      expected: /Knives, gloves and agents cannot hold stickers/,
      forbidden: /inst_|slot 0|invalid sticker craft/,
    },
    {
      code: 'item_locked',
      message: 'item `inst_abcdef` is locked until 1766210001000',
      expected: /AK-47 \| Redline is locked on Vault\/Trade, so its stickers cannot be scraped/,
      forbidden: /inst_|1766210001000/,
    },
    {
      code: 'collateral_locked',
      message: 'item `inst_abcdef` is locked as credit collateral',
      expected: /AK-47 \| Redline is pledged as credit collateral/,
      forbidden: /inst_/,
    },
    {
      code: 'profile_retired',
      message: 'profile is retired',
      expected: /profile has been retired/,
      forbidden: /inst_|slot 0/,
    },
    {
      code: 'insufficient_items',
      message: 'insufficient items for `sticker-banana_stack`: 1 requested, 0 available',
      expected: /not enough available Sticker \| Banana units/,
      forbidden: /inst_|sticker-banana_stack|slot 0/,
    },
    {
      code: 'instance_not_found',
      message: 'item instance not found',
      expected: /AK-47 \| Redline could not be found in your inventory/,
      forbidden: /inst_|slot 0/,
    },
  ])('maps $code to display-safe copy', ({ code, message, expected, forbidden }) => {
    const text = stickerScrapeErrorMessage(new ApiError(400, code, message), context)
    expect(text).toMatch(expected)
    expect(text).not.toMatch(forbidden)
  })

  it('keeps the generic fallback free of raw ids and backend messages', () => {
    const text = stickerScrapeErrorMessage(
      new ApiError(500, 'unknown_code', 'failed for inst_secret at slot 0'),
      context,
    )
    expect(text).toBe(
      'Could not scrape Sticker | Banana from slot 1 of AK-47 | Redline. Refresh the item and try again.',
    )
    expect(text).not.toMatch(/inst_|slot 0|unknown_code/)
  })

  it('marks stale or lock-related errors for inventory/credit refetch', () => {
    for (const code of [
      'invalid_sticker_scrape',
      'invalid_sticker_craft',
      'item_locked',
      'collateral_locked',
      'instance_not_found',
    ]) {
      expect(isStaleStickerScrapeError(new ApiError(400, code, 'raw inst_1'))).toBe(true)
    }
    expect(isStaleStickerScrapeError(new ApiError(400, 'profile_retired', 'retired'))).toBe(false)
    expect(isStaleStickerScrapeError(new ApiError(400, 'insufficient_items', 'items'))).toBe(false)
    expect(isStaleStickerScrapeError(new Error('network'))).toBe(false)
  })
})
