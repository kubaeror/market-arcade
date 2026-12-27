import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem, TradeUpPreviewResponse, TradeUpResultResponse } from '../../api/types'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { makeInventoryItem } from '../../test/gamesFixtures'
import { TradeUpPage } from './TradeUpPage'

const hoisted = vi.hoisted(() => ({
  preview: vi.fn(),
  execute: vi.fn(),
  lookup: vi.fn(),
  lookupMap: new Map(),
  items: [] as InventoryItem[],
}))

vi.mock('../../api/endpoints', () => ({
  tradeupsApi: {
    preview: hoisted.preview,
    execute: hoisted.execute,
  },
  marketApi: {
    lookup: hoisted.lookup,
  },
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: hoisted.items },
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => hoisted.lookupMap,
}))

const outputSku = 'skin-41061f8a5cc4_ft_normal'
const resolvedName = '★ AK-47 | Redline (Field-Tested)'

function items(): InventoryItem[] {
  return Array.from({ length: 10 }, (_, index) =>
    makeInventoryItem({
      id: `inst_${index + 1}`,
      instance_id: `inst_${index + 1}`,
      rarity: 'rarity_mythical_weapon',
      rarity_name: 'Restricted',
      float_micro: 100_000 + index,
    }),
  )
}

describe('TradeUpPage result toast naming', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    const inventory = items()
    hoisted.items = inventory
    hoisted.lookupMap = new Map([
      [outputSku, { name: resolvedName, base_name: 'AK-47 | Redline', image: 'out.png' }],
    ])
    hoisted.lookup.mockResolvedValue({
      items: [
        {
          sku: outputSku,
          base_id: 'skin-41061f8a5cc4',
          name: resolvedName,
          base_name: 'AK-47 | Redline',
        },
      ],
      missing: [],
      revision: 1,
      world_time_ms: 1_000_000,
    })
    hoisted.preview.mockImplementation(async ({ instance_ids }: { instance_ids: string[] }) => {
      const preview: TradeUpPreviewResponse = {
        revision: 1,
        world_time_ms: 1_000_000,
        instance_ids,
        input_skus: instance_ids.map(() => 'skin-ak47-redline_ft_normal'),
        rarity: 'rarity_mythical_weapon',
        contract_kind: 'standard',
        output_rarity: 'rarity_legendary_weapon',
        edition: 'normal',
        stat_trak: false,
        required_inputs: 10,
        input_cost_basis_cents: 10_000,
        normalized_float_avg_micro: 100_000,
        lock_ms: 86_400_000,
        collections: [],
        possible_outputs: [],
        ev_cents: 12_000,
      }
      return preview
    })
    hoisted.execute.mockResolvedValue({
      revision: 2,
      world_time_ms: 1_000_000,
      consumed_instance_ids: inventory.map((item) => item.id),
      collection: null,
      output_instance_id: 'inst_new',
      output_sku: outputSku,
      output_base_id: 'skin-41061f8a5cc4',
      output_rarity: 'rarity_legendary_weapon',
      float_micro: 100_000,
      wear: 'ft',
      edition: 'normal',
      pattern_seed: 12,
      pattern_label: null,
      cost_basis_cents: 10_000,
      estimated_value_cents: 12_000,
      lock_until_ms: 86_400_000,
      normalized_float_avg_micro: 100_000,
      // Even if a legacy server message leaks the raw SKU, the UI toast uses
      // the resolved catalog name.
      message: `Received ${outputSku}`,
    } satisfies TradeUpResultResponse)
  })

  it('shows the resolved catalog name in the success toast instead of the raw SKU', async () => {
    const user = userEvent.setup()
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter
            initialEntries={[
              `/trade-up?pick=${items()
                .map((item) => item.id)
                .join(',')}`,
            ]}
          >
            <TradeUpPage />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    const signButtons = await screen.findAllByRole('button', { name: 'Sign contract' })
    const openConfirm = signButtons[0]
    await waitFor(() => expect(openConfirm).toBeEnabled())
    await user.click(openConfirm)
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: 'Sign contract' }))
    await waitFor(() => expect(hoisted.execute).toHaveBeenCalledTimes(1))
    expect(await screen.findByText(`Trade-Up forged ${resolvedName}.`)).toBeInTheDocument()
    expect(screen.queryByText(/Received skin-/)).not.toBeInTheDocument()
    expect(screen.queryByText(new RegExp(outputSku))).not.toBeInTheDocument()
  })
})
