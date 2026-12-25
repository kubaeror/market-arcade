import { describe, expect, it } from 'vitest'

import { sellToVaultCtaLabel } from './sell'

describe('sellToVaultCtaLabel', () => {
  it('never flashes a zero-item or zero-dollar CTA while quoting', () => {
    expect(sellToVaultCtaLabel({ selectedCount: 0, blocked: false, previewLoading: false })).toBe(
      'Select items to sell',
    )
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: false, previewLoading: true })).toBe(
      'Quoting 2 items…',
    )
    expect(
      sellToVaultCtaLabel({
        selectedCount: 1,
        blocked: false,
        previewLoading: true,
      }),
    ).toBe('Quoting 1 item…')
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: true, previewLoading: false })).toBe(
      'Vault is not buying',
    )
    expect(
      sellToVaultCtaLabel({
        selectedCount: 2,
        blocked: false,
        previewLoading: false,
        previewItemCount: 2,
        previewTotalCents: 1_250,
      }),
    ).toBe('Sell 2 items · $12.50')
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: false, previewLoading: false })).toBe(
      'Sell 2 items',
    )
  })
})
