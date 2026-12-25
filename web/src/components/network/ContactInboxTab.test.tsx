import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { ContactDetail, ExchangeOffer, InventoryItem } from '../../api/types'
import { ContactInboxTab } from './ContactInboxTab'

const hoisted = vi.hoisted(() => ({
  lookup: new Map<string, { name: string; image: string; rarity_name: string; rarity_color: string }>(),
  inventory: [] as InventoryItem[],
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => hoisted.lookup,
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: hoisted.inventory, total: hoisted.inventory.length },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

const contact = {
  id: 'mara_voss',
  name: 'Mara Voss',
  nickname: 'The Ledger',
} as unknown as ContactDetail

const offer: ExchangeOffer = {
  id: 'xoff_000777',
  profile_id: 'p_me',
  partner_id: 'contact_mara_voss',
  partner_actor: 'contact_mara_voss',
  model: 'fair_value',
  initiator: 'profile',
  status: 'pending',
  profile_gives_instances: ['inst_contact_1'],
  profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
  profile_receives_instances: [],
  profile_receives_stacks: [{ sku: 'key-1_stack', qty: 1 }],
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  commission_bps: 300,
  commission_cents: 1,
  profile_gives_value_cents: 33,
  partner_gives_value_cents: 12,
  message: 'Swap?',
  decline_reason: null,
  counter_profile_topup_cents: null,
  counter_of: null,
  created_at_ms: 1_000,
  expires_at_ms: 50_000,
  settlement: null,
}

describe('ContactInboxTab partner offer flow', () => {
  it('renders contact offers as CS.MONEY item cards alongside messages', async () => {
    hoisted.lookup = new Map([
      [
        'sticker-34_stack',
        {
          name: 'Sticker | Banana',
          image: 'sticker-34.png',
          rarity_name: 'Consumer Grade',
          rarity_color: '#b0c3d9',
        },
      ],
      [
        'key-1_stack',
        {
          name: 'CS20 Case Key',
          image: 'key-1.png',
          rarity_name: 'Base Grade',
          rarity_color: '#b0c3d9',
        },
      ],
    ])
    hoisted.inventory = [
      {
        kind: 'instance',
        id: 'inst_contact_1',
        instance_id: 'inst_contact_1',
        stack_id: null,
        sku: 'skin-ak-redline_ft_normal',
        base_id: 'skin-ak-redline',
        name: 'AK-47 | Redline',
        base_name: 'AK-47 | Redline',
        image: 'ak.png',
        category: 'rifles',
        category_name: 'Rifles',
        rarity: 'rarity_classified',
        rarity_name: 'Classified',
        rarity_color: '#d32ce6',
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
        sticker_previews: [],
        locked: false,
        lock_kind: null,
        unlock_at_ms: null,
        escrow_order_id: null,
        status: 'available',
        cost_basis_cents: 900,
        unit_cost_cents: 900,
        value_cents: 1_000,
        unit_value_cents: 1_000,
        pnl_cents: 100,
        acquired_at_ms: 0,
        source: 'vault',
        locker_id: null,
        effective_locker_id: null,
        tags: [],
        provenance_eligible: false,
      },
    ]
    const onMarkRead = vi.fn()
    const user = userEvent.setup()
    render(
      <MemoryRouter>
        <ContactInboxTab
          contact={contact}
          messages={[
            {
              id: 1,
              subject: 'Trust milestone',
              body: 'Mara noticed your trades.',
              read: false,
              at_ms: 900,
              world_time_ms: 1_000,
            },
          ]}
          readError={null}
          openContactOffers={[offer]}
          contactOffers={[offer]}
          offersLoading={false}
          markReadPendingId={undefined}
          onMarkRead={onMarkRead}
          onClose={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Trust milestone')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Mark read' }))
    expect(onMarkRead).toHaveBeenCalledTimes(1)

    const card = screen.getByTestId('contact-offer-card')
    expect(within(card).getByText(/Offer #000777/)).toBeInTheDocument()
    expect(within(card).getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(within(card).getAllByText(/Classified/).length).toBeGreaterThan(0)
    expect(within(card).getByText('Sticker | Banana')).toBeInTheDocument()
    expect(within(card).getByText('CS20 Case Key')).toBeInTheDocument()
    expect(within(card).getAllByTestId('offer-item-tile')).toHaveLength(3)
    expect(card.querySelector('img[src="/images/ak.png"]')).toBeTruthy()
    expect(within(card).getByText('$0.33')).toBeInTheDocument()
    expect(within(card).getByText('$0.12')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open inbox' })).toHaveAttribute(
      'href',
      '/exchange?tab=offers',
    )
  })
})
