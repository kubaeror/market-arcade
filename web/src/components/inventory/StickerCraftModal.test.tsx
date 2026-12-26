import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  InventoryItem,
  StickerCraftPreviewResponse,
  StickerCraftResultResponse,
} from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { StickerCraftModal } from './StickerCraftModal'

const { stickerPreviewMock, stickerApplyMock } = vi.hoisted(() => ({
  stickerPreviewMock: vi.fn(),
  stickerApplyMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  itemSystemsApi: {
    stickerPreview: stickerPreviewMock,
    stickerApply: stickerApplyMock,
  },
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: [stickerStack] },
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  }),
}))

const stickerStack: InventoryItem = {
  kind: 'stack',
  id: 'stk_sticker_a',
  instance_id: null,
  stack_id: 'stk_sticker_a',
  sku: 'sticker-a_stack',
  base_id: 'sticker-a',
  name: 'Sticker A',
  base_name: 'Sticker A',
  image: 'sticker-a.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_rare',
  rarity_name: 'High Grade',
  rarity_color: '#4b69ff',
  collection: null,
  collection_name: null,
  qty: 5,
  float_micro: null,
  wear: null,
  wear_name: null,
  edition: null,
  pattern_label: null,
  pattern_tier: null,
  stickers: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 100,
  unit_cost_cents: 20,
  value_cents: 100,
  unit_value_cents: 20,
  pnl_cents: 0,
  acquired_at_ms: 1,
  source: 'vault',
  locker_id: null,
  effective_locker_id: 'locker_1',
  tags: [],
  provenance_eligible: false,
  item_type: 'sticker',
  container_type: null,
  is_container: false,
  container_key_sku: null,
  container_keys_owned: null,
  container_opens_available: null,
  container_ev_per_open_cents: null,
}

const instance: InventoryItem = {
  kind: 'instance',
  id: 'inst_1',
  instance_id: 'inst_1',
  stack_id: null,
  sku: 'skin-ak-redline_ft_normal',
  base_id: 'skin-ak-redline',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'skin-ak.png',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_mythical_weapon',
  rarity_name: 'Restricted',
  rarity_color: '#8847ff',
  collection: null,
  collection_name: null,
  qty: 1,
  float_micro: 123_456,
  wear: 'ft',
  wear_name: 'Field-Tested',
  edition: 'normal',
  pattern_label: null,
  pattern_tier: null,
  stickers: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 1_000,
  unit_cost_cents: 1_000,
  value_cents: 1_200,
  unit_value_cents: 1_200,
  pnl_cents: 200,
  acquired_at_ms: 1,
  source: 'vault',
  locker_id: null,
  effective_locker_id: 'locker_1',
  tags: [],
  provenance_eligible: false,
  item_type: 'skin',
  container_type: null,
  is_container: false,
  container_key_sku: null,
  container_keys_owned: null,
  container_opens_available: null,
  container_ev_per_open_cents: null,
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((res) => {
    resolve = res
  })
  return { promise, resolve }
}

function stickerPreview(
  requestedQty: number,
  overrides: Partial<StickerCraftPreviewResponse> = {},
): StickerCraftPreviewResponse {
  return {
    revision: 5,
    world_time_ms: 1_766_210_000_000,
    instance_id: 'inst_1',
    sku: 'skin-ak-redline_ft_normal',
    slots_total: 5,
    slots_used: 0,
    slots_free: 5,
    requested_qty: requestedQty,
    planned: Array.from({ length: requestedQty }, (_, slot) => ({
      slot,
      sticker_sku: 'sticker-a_stack',
      cost_basis_cents: 20,
    })),
    sticker_cost_basis_cents: 20 * requestedQty,
    current_basis_cents: 1_000,
    new_basis_cents: 1_000 + 20 * requestedQty,
    current_value_cents: 1_200,
    new_value_cents: 1_200 + 10 * requestedQty,
    sticker_uplift_cents: 10 * requestedQty,
    sticker_premium_bps: 100 * requestedQty,
    ...overrides,
  }
}

function result(qty: number): StickerCraftResultResponse {
  return {
    revision: 6,
    world_time_ms: 1_766_210_000_100,
    instance_id: 'inst_1',
    sku: 'skin-ak-redline_ft_normal',
    applied: Array.from({ length: qty }, (_, slot) => ({
      slot,
      sticker_sku: 'sticker-a_stack',
      applied_at_ms: 1_766_210_000_100,
      cost_basis_cents: 20,
    })),
    applied_qty: qty,
    sticker_cost_basis_cents: 20 * qty,
    cost_basis_cents: 1_000 + 20 * qty,
    slots_used: qty,
    value_cents: 1_200 + 10 * qty,
    sticker_uplift_cents: 10 * qty,
    message: `Applied ${qty} sticker(s)`,
  }
}

function renderModal(instanceOverride: InventoryItem = instance) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <StickerCraftModal open onClose={() => undefined} instance={instanceOverride} />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('StickerCraftModal preview freshness', () => {
  beforeEach(() => {
    stickerPreviewMock.mockReset()
    stickerApplyMock.mockReset()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('keeps Apply disabled after selection changes until the matching preview resolves', async () => {
    const first = deferred<StickerCraftPreviewResponse>()
    const second = deferred<StickerCraftPreviewResponse>()
    stickerPreviewMock.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    stickerApplyMock.mockResolvedValueOnce(result(2))
    renderModal()

    const addButton = screen.getByRole('button', { name: 'Add Sticker A to next slot' })
    fireEvent.click(addButton)
    await waitFor(() => expect(stickerPreviewMock).toHaveBeenCalledTimes(1))
    expect(stickerPreviewMock).toHaveBeenCalledWith('inst_1', {
      stickers: [{ sku: 'sticker-a_stack', qty: 1 }],
    })

    const applyOne = screen.getByRole('button', { name: 'Apply 1 sticker' })
    expect(applyOne).toBeDisabled()
    await act(async () => {
      first.resolve(stickerPreview(1))
    })
    await waitFor(() => expect(screen.getByRole('button', { name: 'Apply 1 sticker' })).toBeEnabled())

    // Change the selection while the first preview is still displayed.
    fireEvent.click(addButton)
    await waitFor(() => expect(stickerPreviewMock).toHaveBeenCalledTimes(2))
    expect(stickerPreviewMock).toHaveBeenLastCalledWith('inst_1', {
      stickers: [{ sku: 'sticker-a_stack', qty: 2 }],
    })
    const applyTwoWhileLoading = screen.getByRole('button', { name: 'Apply 2 stickers' })
    expect(applyTwoWhileLoading).toBeDisabled()
    // Old preview data must not be actionable while the new preview is pending.
    expect(screen.queryByText('2 planned')).not.toBeInTheDocument()
    fireEvent.click(applyTwoWhileLoading)
    expect(stickerApplyMock).not.toHaveBeenCalled()

    await act(async () => {
      second.resolve(stickerPreview(2))
    })
    const applyTwo = await screen.findByRole('button', { name: 'Apply 2 stickers' })
    await waitFor(() => expect(applyTwo).toBeEnabled())
    fireEvent.click(applyTwo)

    await waitFor(() => expect(stickerApplyMock).toHaveBeenCalledTimes(1))
    expect(stickerApplyMock).toHaveBeenCalledWith('inst_1', {
      stickers: [{ sku: 'sticker-a_stack', qty: 2 }],
    })
    expect(await screen.findByTestId('sticker-success')).toBeInTheDocument()
  })

  it('shows five slots, accepts five stickers and rejects a sixth pick', async () => {
    stickerPreviewMock.mockImplementation(async (_instanceId: string, body: { stickers: Array<{ qty: number }> }) =>
      stickerPreview(body.stickers[0]?.qty ?? 0),
    )
    stickerApplyMock.mockResolvedValueOnce(result(5))
    renderModal()

    const addButton = screen.getByRole('button', { name: 'Add Sticker A to next slot' })
    for (let index = 0; index < 5; index += 1) {
      fireEvent.click(addButton)
    }
    expect(screen.getByText('Slot 5')).toBeInTheDocument()
    expect(screen.queryByText('Slot 6')).not.toBeInTheDocument()
    expect(addButton).toBeDisabled()
    expect(stickerPreviewMock).toHaveBeenLastCalledWith('inst_1', {
      stickers: [{ sku: 'sticker-a_stack', qty: 5 }],
    })

    const apply = await screen.findByRole('button', { name: 'Apply 5 stickers' })
    await waitFor(() => expect(apply).toBeEnabled())
    fireEvent.click(apply)

    await waitFor(() =>
      expect(stickerApplyMock).toHaveBeenCalledWith('inst_1', {
        stickers: [{ sku: 'sticker-a_stack', qty: 5 }],
      }),
    )
    expect(await screen.findByTestId('sticker-success')).toHaveTextContent('5 / 5')
  })

  it('resolves applied sticker preview names from server previews', () => {
    renderModal({
      ...instance,
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-a_stack',
          applied_at_ms: 1_766_210_000_000,
          cost_basis_cents: 20,
        },
      ],
      sticker_previews: [
        {
          slot: 0,
          sticker_sku: 'sticker-a_stack',
          name: 'Sticker | Resolved Server Name',
          image: 'sticker-a.png',
          value_cents: 20,
        },
      ],
      sticker_slots: 5,
      sticker_slots_free: 4,
    })
    expect(screen.getByText('Sticker | Resolved Server Name')).toBeInTheDocument()
    expect(screen.getAllByText(/1\/5 slots used/).length).toBeGreaterThanOrEqual(1)
  })

  it.each(['knives', 'gloves', 'agents'])(
    'disables sticker craft with a clear reason for %s and hides stack picker',
    (category) => {
      renderModal({
        ...instance,
        sku: 'skin-karambit-doppler_fn_normal',
        base_id: 'skin-karambit-doppler',
        name: '★ Karambit | Doppler',
        base_name: '★ Karambit | Doppler',
        category,
        category_name: category,
        stickers: [],
        sticker_previews: [],
        sticker_slots: 0,
        sticker_slots_free: 0,
      })
      expect(screen.getAllByText('Knives, gloves and agents cannot hold stickers').length).toBeGreaterThanOrEqual(1)
      expect(screen.getByRole('button', { name: 'Pick stickers to apply' })).toBeDisabled()
      expect(screen.queryByRole('button', { name: /to next slot/ })).not.toBeInTheDocument()
      expect(screen.queryByText(/free slot/i)).not.toBeInTheDocument()
    },
  )
})
