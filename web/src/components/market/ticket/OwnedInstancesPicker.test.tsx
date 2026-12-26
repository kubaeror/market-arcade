import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { OwnedInstancesPicker } from './TicketParts'
import type { OwnedInstance } from './useOwnedInventory'

const base: OwnedInstance = {
  id: 'inst_ok',
  locked: false,
  status: 'available',
  floatMicro: 123_456,
  wearName: 'Field-Tested',
  valueCents: 1_200,
  unlockAtMs: null,
  lockLabel: null,
  blockedReason: null,
  lockAriaLabel: null,
}

describe('OwnedInstancesPicker platform lock matrix', () => {
  it('disables Market-locked and legacy-both instances but keeps Vault/Trade-only locks selectable', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const instances: OwnedInstance[] = [
      base,
      {
        ...base,
        id: 'inst_market',
        locked: true,
        status: 'locked',
        lockLabel: 'Locked on Market · 42 min',
        blockedReason: 'Locked on Market until Sat, 20 Dec · 06:35',
        lockAriaLabel: 'Locked on Market until Sat, 20 Dec · 06:35 — Market actions are disabled',
      },
      {
        ...base,
        id: 'inst_vault',
        locked: false,
        status: 'locked',
        lockLabel: 'Locked on Vault/Trade · 42 min',
        lockAriaLabel: 'Locked on Vault/Trade — Vault/Trade actions are disabled',
      },
      {
        ...base,
        id: 'inst_legacy',
        locked: true,
        status: 'locked',
        lockLabel: 'Locked · 42 min',
        blockedReason: 'Locked until Sat, 20 Dec · 06:35',
        lockAriaLabel: 'Locked until Sat, 20 Dec · 06:35 — Market and Vault/Trade actions are disabled',
      },
    ]
    render(
      <OwnedInstancesPicker
        instances={instances}
        selectedIds={[]}
        onChange={onChange}
        loading={false}
      />,
    )
    const marketCheckbox = screen.getByRole('checkbox', {
      name: /Owned item \(instance #market\) \(Locked on Market until/,
    })
    expect(marketCheckbox).toBeDisabled()
    const vaultCheckbox = screen.getByRole('checkbox', {
      name: 'Owned item (instance #vault)',
    })
    expect(vaultCheckbox).toBeEnabled()
    expect(screen.getByText('Locked on Vault/Trade · 42 min (Market ok)')).toBeInTheDocument()
    const legacyCheckbox = screen.getByRole('checkbox', {
      name: /Owned item \(instance #legacy\) \(Locked until/,
    })
    expect(legacyCheckbox).toBeDisabled()

    await user.click(screen.getByRole('button', { name: 'Select all available' }))
    expect(onChange).toHaveBeenCalledWith(['inst_ok', 'inst_vault'])
  })
})
