import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { marketApi } from '../../api/endpoints'
import type { MarketItemSummary } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { WantedCreateModal } from './WantedCreateModal'

afterEach(() => {
  vi.restoreAllMocks()
})

const tradable = {
  sku: 'skin-ak-redline_ft_normal',
  base_id: 'skin-ak-redline',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'skin.png',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_legendary_weapon',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  wear: 'ft',
  wear_name: 'Field-Tested',
  edition: 'normal',
  kind: 'unique_skin_variant',
  stackable: false,
  best_ask_cents: 5_920,
  reference_price_cents: 6_000,
  fvm_cents: 5_900,
} as unknown as MarketItemSummary

const nonTradable = {
  ...tradable,
  sku: 'key-cs20_stack',
  base_id: 'key-cs20',
  name: 'AK-47 Case Key',
  base_name: 'AK-47 Case Key',
  tradable: false,
} as unknown as MarketItemSummary

describe('WantedCreateModal target search', () => {
  it('filters non-tradable SKUs from wanted target results', async () => {
    const user = userEvent.setup()
    vi.spyOn(marketApi, 'items').mockResolvedValue({
      items: [tradable, nonTradable],
      total: 2,
      page: 1,
      per_page: 16,
      total_pages: 1,
      revision: 1,
      world_time_ms: 0,
    })
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedCreateModal open onClose={vi.fn()} vaultBalanceCents={100_000} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    await user.type(
      screen.getByPlaceholderText('Search catalog by name, weapon or collection (min 2 chars)…'),
      'ak',
    )
    await waitFor(() => expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument())
    expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(screen.queryByText('AK-47 Case Key')).not.toBeInTheDocument()
  })
})
