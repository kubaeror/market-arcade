import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { ArmoryPassesView } from '../../api/types'
import { ArmoryPassPanel } from './ArmoryPassPanel'
import { RotationHero } from './RotationHero'

function renderWithQuery(ui: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { mutations: { retry: false } } })
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>)
}

function passesView(overrides: Partial<ArmoryPassesView> = {}): ArmoryPassesView {
  return {
    max_active_passes: 5,
    active_count: 1,
    free_slots: 4,
    pass_price_cents: 999,
    credits_per_pass: 40,
    xp_per_credit: 100,
    xp_target: 4_000,
    passes: [
      {
        id: 'apass_000001',
        activated_at_ms: 1_000,
        xp_credit_progress: 1_250,
        completed: false,
        completed_at_ms: null,
        rotation_index: 0,
        credits_earned: 12,
      },
    ],
    ...overrides,
  }
}

describe('ArmoryPassPanel', () => {
  it('renders active pass progress and opens activation confirmation with balance after', () => {
    renderWithQuery(
      <ArmoryPassPanel passes={passesView()} credits={12} vaultBalanceCents={50_000} />,
    )
    expect(screen.getAllByText('12 / 40 credits').length).toBeGreaterThan(0)
    expect(screen.getByText('1,250 / 4,000 XP')).toBeInTheDocument()
    const activate = screen.getByRole('button', { name: /Activate pass — \$9.99/ })
    expect(activate).toBeEnabled()
    fireEvent.click(activate)
    const dialog = screen.getByRole('dialog')
    expect(dialog).toHaveTextContent('Vault Balance after')
    expect(dialog).toHaveTextContent('$490.01')
    expect(dialog).toHaveTextContent('Pay $9.99 & activate')
  })

  it('disables activation when all 5 pass slots are active', () => {
    renderWithQuery(
      <ArmoryPassPanel
        passes={passesView({ active_count: 5, free_slots: 0 })}
        credits={0}
        vaultBalanceCents={50_000}
      />,
    )
    expect(screen.getByRole('button', { name: /Activate pass — \$9.99/ })).toBeDisabled()
    expect(screen.getByText(/All 5 pass slots are active/)).toBeInTheDocument()
  })

  it('disables activation when Vault Balance is insufficient', () => {
    renderWithQuery(
      <ArmoryPassPanel passes={passesView()} credits={0} vaultBalanceCents={500} />,
    )
    expect(screen.getByRole('button', { name: /Activate pass — \$9.99/ })).toBeDisabled()
    expect(screen.getByText(/Insufficient Vault Balance/)).toBeInTheDocument()
  })
})

describe('RotationHero', () => {
  it('shows rotation details, API-driven pass copy, locked preview hint and active preview hint', () => {
    const rotation = {
      rotation_index: 2,
      theme: 'Edge & Grip',
      started_at_ms: 0,
      ends_at_ms: 10_000,
      rotation_weeks: 4,
      remaining_ms: 5_000,
    }
    const passes = passesView({
      pass_price_cents: 1_234,
      xp_per_credit: 250,
      credits_per_pass: 25,
      max_active_passes: 3,
      active_count: 1,
      free_slots: 2,
    })
    const { rerender } = render(
      <MemoryRouter>
        <RotationHero
          rotation={rotation}
          credits={25}
          passes={passes}
          offerCount={12}
          previewLeadDays={0}
          worldTimeMs={5_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Edge & Grip')).toBeInTheDocument()
    expect(screen.getByText('Armory rotation #2')).toBeInTheDocument()
    expect(screen.getByText(/Next rotation preview is locked/i)).toBeInTheDocument()
    expect(screen.getByText('25')).toBeInTheDocument()
    expect(screen.getAllByText('$12.34').length).toBeGreaterThan(0)
    expect(screen.getByText(/every 250 XP you earn/i)).toBeInTheDocument()
    expect(screen.getByText(/up to 25 credits per pass/i)).toBeInTheDocument()
    expect(screen.getByText('4-week cycle')).toBeInTheDocument()
    expect(screen.getByText('12 themed offers')).toBeInTheDocument()
    rerender(
      <MemoryRouter>
        <RotationHero
          rotation={rotation}
          credits={25}
          passes={passes}
          offerCount={12}
          previewLeadDays={3}
          worldTimeMs={5_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Rotation preview active/i)).toBeInTheDocument()
    expect(screen.getByText(/up to 3 days before rollover/i)).toBeInTheDocument()
  })

  it('renders a zero offer count honestly instead of falling back to 12', () => {
    const rotation = {
      rotation_index: 2,
      theme: 'Edge & Grip',
      started_at_ms: 0,
      ends_at_ms: 10_000,
      rotation_weeks: 4,
      remaining_ms: 5_000,
    }
    render(
      <MemoryRouter>
        <RotationHero
          rotation={rotation}
          credits={0}
          passes={passesView()}
          offerCount={0}
          previewLeadDays={0}
          worldTimeMs={5_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('0 themed offers')).toBeInTheDocument()
    expect(screen.queryByText('12 themed offers')).not.toBeInTheDocument()
  })
})
