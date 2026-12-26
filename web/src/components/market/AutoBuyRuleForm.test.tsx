import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { marketApi } from '../../api/endpoints'
import type { MarketItemSummary } from '../../api/types'
import { EMPTY_AUTO_BUY_FORM } from '../../lib/autoBuy'
import { AutoBuyRuleForm } from './AutoBuyRuleForm'

afterEach(() => {
  vi.restoreAllMocks()
})

const item = {
  sku: 'skin-ak47-redline_ft_normal',
  base_id: 'skin-ak47-redline',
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

describe('AutoBuyRuleForm', () => {
  it('formats target ask prices as USD and gives the sticker picker a friendly label', async () => {
    const user = userEvent.setup()
    vi.spyOn(marketApi, 'items').mockResolvedValue({
      items: [item],
      total: 1,
      page: 1,
      per_page: 8,
      total_pages: 1,
      revision: 1,
      world_time_ms: 0,
    })
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <AutoBuyRuleForm
          form={EMPTY_AUTO_BUY_FORM}
          formError={null}
          submitting={false}
          editing={false}
          onChange={vi.fn()}
          onCancel={vi.fn()}
          onSubmit={vi.fn()}
        />
      </QueryClientProvider>,
    )
    expect(screen.getByText('Required sticker')).toBeInTheDocument()
    expect(screen.getByText('Required sticker').closest('label')).toBeNull()
    expect(screen.getByLabelText('Required sticker').tagName).toBe('INPUT')
    expect(screen.queryByPlaceholderText('e.g. sticker-34_stack')).not.toBeInTheDocument()
    await user.type(screen.getByLabelText('Search SKU to target'), 'redline')
    await waitFor(() => expect(screen.getByText('ask $59.20')).toBeInTheDocument())
    expect(screen.queryByText('ask 5920¢')).not.toBeInTheDocument()
  })

  it('shows a neutral loading placeholder instead of a raw SKU while target lookup is pending', async () => {
    vi.spyOn(marketApi, 'lookup').mockImplementation(() => new Promise(() => {}))
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <AutoBuyRuleForm
          form={{
            ...EMPTY_AUTO_BUY_FORM,
            selectorMode: 'sku',
            sku: 'crate-4669_stack',
            targetLabel: '',
          }}
          formError={null}
          submitting={false}
          editing={false}
          onChange={vi.fn()}
          onCancel={vi.fn()}
          onSubmit={vi.fn()}
        />
      </QueryClientProvider>,
    )
    expect(screen.getByText('Loading target…')).toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
  })

  it('hides non-tradable SKUs from auto-buy target results defensively', async () => {
    const user = userEvent.setup()
    const nonTradable = {
      ...item,
      sku: 'key-ak47_stack',
      base_id: 'key-ak47',
      name: 'AK-47 | Case Key',
      base_name: 'AK-47 | Case Key',
      tradable: false,
    } as unknown as MarketItemSummary
    vi.spyOn(marketApi, 'items').mockResolvedValue({
      items: [item, nonTradable],
      total: 2,
      page: 1,
      per_page: 8,
      total_pages: 1,
      revision: 1,
      world_time_ms: 0,
    })
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <AutoBuyRuleForm
          form={EMPTY_AUTO_BUY_FORM}
          formError={null}
          submitting={false}
          editing={false}
          onChange={vi.fn()}
          onCancel={vi.fn()}
          onSubmit={vi.fn()}
        />
      </QueryClientProvider>,
    )
    await user.type(screen.getByLabelText('Search SKU to target'), 'ak-47')
    await waitFor(() => expect(screen.getByText(/AK-47 \| Redline/)).toBeInTheDocument())
    expect(screen.queryByText('AK-47 | Case Key')).not.toBeInTheDocument()
  })
})
