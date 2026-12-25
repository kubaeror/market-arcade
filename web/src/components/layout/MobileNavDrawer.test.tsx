import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { MeResponse } from '../../api/types'
import { MobileNavDrawer } from './MobileNavDrawer'

const me = {
  id: 'p_1',
  name: 'Alice',
  avatar: { initials: 'A', color: '#a34d7a' },
  difficulty: 'standard',
  balances: { market_cents: 123_45, vault_cents: 678_90 },
} as unknown as MeResponse

describe('MobileNavDrawer', () => {
  it('exposes Market and Vault balances in the mobile navigation drawer', () => {
    render(
      <MemoryRouter initialEntries={['/market']}>
        <MobileNavDrawer
          open
          onClose={vi.fn()}
          me={me}
          onLeave={vi.fn()}
          leaving={false}
        />
      </MemoryRouter>,
    )
    const balances = screen.getByTestId('mobile-balances')
    expect(within(balances).getByText('Market Balance')).toBeInTheDocument()
    expect(within(balances).getByText('$123.45')).toBeInTheDocument()
    expect(within(balances).getByText('Vault Balance')).toBeInTheDocument()
    expect(within(balances).getByText('$678.90')).toBeInTheDocument()
    // Generic-role wrappers must not carry redundant aria-labels.
    expect(balances.querySelector('div[aria-label]')).toBeNull()
  })
})
