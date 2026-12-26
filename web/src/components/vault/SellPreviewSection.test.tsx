import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { BuybackPreviewResponse } from '../../api/types'
import { SellPreviewSection } from './SellPreviewSection'

function preview(overrides: Partial<BuybackPreviewResponse> = {}): BuybackPreviewResponse {
  return {
    revision: 5,
    world_time_ms: 1_766_210_000_000,
    lines: [
      {
        index: 0,
        kind: 'stack',
        instance_id: null,
        sku: 'sticker-34_stack',
        display_name: 'Sticker | Banana',
        qty: 2,
        unit_price_cents: 60,
        line_total_cents: 120,
        retail_sale_cents: 99,
        intake_state: 'open',
        category_state: 'open',
      },
    ],
    total_cents: 120,
    item_count: 2,
    quota: {
      used_units: 2,
      limit_units: 10,
      remaining_units: 10,
      remaining_value_cents: 100_000,
      limit_value_cents: 500_000,
      window_ms: 86_400_000,
    } as unknown as BuybackPreviewResponse['quota'],
    reserve_cents: 10_000,
    reserve_after_cents: 9_880,
    balance_cents: 100_000,
    quota_reset_at_ms: null,
    ...overrides,
  }
}

function renderSection(overrides: Partial<React.ComponentProps<typeof SellPreviewSection>> = {}) {
  const props: React.ComponentProps<typeof SellPreviewSection> = {
    intakeError: false,
    selectedCount: 2,
    preview: preview(),
    previewLoading: false,
    previewError: null,
    previewBlockingError: null,
    blocked: false,
    blockedMessage: null,
    limitedIntake: false,
    executeError: null,
    primaryCandidate: null,
    primaryWatched: false,
    toggleWatchPending: false,
    onToggleNotify: vi.fn(),
    onClose: vi.fn(),
    shownTierMultiplierBps: null,
    shownReserveMultiplierBps: null,
    now: 1_000,
    onRetryPreview: vi.fn(),
    ...overrides,
  }
  return render(
    <MemoryRouter>
      <SellPreviewSection {...props} />
    </MemoryRouter>,
  )
}

describe('SellPreviewSection', () => {
  it('shows catalog display names in buyback preview rows without raw SKUs', () => {
    renderSection()
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText('sticker-34_stack')).not.toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('uses caller name resolution when a preview row lacks display_name', () => {
    renderSection({
      preview: preview({
        lines: [
          {
            ...preview().lines[0]!,
            display_name: null,
          },
        ],
      }),
      nameForSku: (sku) => (sku === 'sticker-34_stack' ? 'Sticker | Banana' : undefined),
    })
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })
})
