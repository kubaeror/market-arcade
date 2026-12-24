import { describe, expect, it } from 'vitest'

import { ApiError, errorMessage, formatApiError } from './client'
import { NON_TRADABLE_ERROR_MESSAGE } from '../lib/tradability'

describe('non-tradable error formatting', () => {
  it('maps item_not_tradable API errors to a friendly message', () => {
    const error = new ApiError(409, 'item_not_tradable', 'item `key-cs20_stack` is not tradable', {
      sku: 'key-cs20_stack',
    })
    expect(errorMessage(error)).toBe(NON_TRADABLE_ERROR_MESSAGE)
    expect(formatApiError(error)).toBe(NON_TRADABLE_ERROR_MESSAGE)
    expect(formatApiError(error)).not.toContain('key-cs20_stack')
  })
})
