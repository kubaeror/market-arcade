import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { marketApi } from '../../api/endpoints'
import type { MarketItemSummary } from '../../api/types'
import { StickerSkuPicker } from './StickerSkuPicker'

afterEach(() => {
  vi.restoreAllMocks()
})

const sticker = {
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  image: 'sticker.png',
  category: 'stickers',
  rarity: 'rarity_common',
  rarity_color: '#b0c3d9',
  stackable: true,
} as unknown as MarketItemSummary

describe('StickerSkuPicker', () => {
  it('stores the canonical SKU internally while showing the sticker display name', async () => {
    const user = userEvent.setup()
    vi.spyOn(marketApi, 'items').mockResolvedValue({
      items: [sticker],
      total: 1,
      page: 1,
      per_page: 8,
      total_pages: 1,
      revision: 1,
      world_time_ms: 0,
    })
    const onChange = vi.fn()
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <StickerSkuPicker value="" onChange={onChange} ariaLabel="Required sticker" />
      </QueryClientProvider>,
    )
    await user.type(screen.getByLabelText('Required sticker'), 'banana')
    const option = await screen.findByRole('option', { name: 'Sticker | Banana' })
    await user.click(option)
    expect(onChange).toHaveBeenCalledWith('sticker-34_stack')
    expect(screen.queryByText('sticker-34_stack')).not.toBeInTheDocument()

    vi.spyOn(marketApi, 'lookup').mockResolvedValue({
      items: [sticker],
      missing: [],
      revision: 1,
      world_time_ms: 0,
    })
    rerender(
      <QueryClientProvider client={client}>
        <StickerSkuPicker value="sticker-34_stack" onChange={onChange} ariaLabel="Required sticker" />
      </QueryClientProvider>,
    )
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText('sticker-34_stack')).not.toBeInTheDocument()
  })
})
