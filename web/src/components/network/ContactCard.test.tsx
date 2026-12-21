import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { Contact, PathView } from '../../api/types'
import { ContactCard } from './ContactCard'

const path: PathView = {
  id: 'architect',
  name: 'The Architect',
  description: '',
  fantasy: 'Move blocks.',
  title_reward: 'title_market_architect',
  patrons: ['mara_voss'],
  allies: [],
  capstone_quest: 'path_architect_16_2',
  active: false,
  capstone_completed: false,
  unlockable: true,
}

const contact: Contact = {
  id: 'mara_voss',
  name: 'Mara Voss',
  nickname: 'The Ledger',
  role: 'Market maker',
  firm: 'Voss Liquidity',
  bio: 'Bio',
  avatar: { initials: 'MV', color: '#2e5d8f', accent: '#7fb2e5' },
  services: ['exchange_partner'],
  voice: null,
  patron_of: ['architect'],
  ally_of: [],
  protected: true,
  unlocked: true,
  level: 2,
  xp: 500,
  next_level_xp: 1_000,
  trust_thresholds: [],
  perks: [
    { level: 1, id: 'fair_value_gauge', name: 'Fair Value Gauge', description: '', feature_tags: ['valuation'], params: {}, unlocked: true },
    { level: 3, id: 'liquidity_radar', name: 'Liquidity Radar', description: '', feature_tags: ['liquidity'], params: {}, unlocked: false },
  ],
  active_features: ['valuation'],
  messages_count: 0,
  unread_count: 0,
}

describe('ContactCard', () => {
  it('renders unlocked contact with trust, patron badge, next perk and service link', () => {
    render(
      <MemoryRouter>
        <ContactCard contact={contact} paths={[path]} onOpen={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.getByText('Mara Voss')).toBeInTheDocument()
    expect(screen.getByText('Trust L2')).toBeInTheDocument()
    expect(screen.getByText('Patron · The Architect')).toBeInTheDocument()
    expect(screen.getByText('Next L3: Liquidity Radar')).toBeInTheDocument()
    const link = screen.getByRole('link', { name: /Open Exchange/i })
    expect(link).toHaveAttribute('href', '/exchange?tab=trade&partner=contact_mara_voss')
  })

  it('renders locked hint and hides service link until unlocked', () => {
    render(
      <MemoryRouter>
        <ContactCard
          contact={{ ...contact, unlocked: false, level: 0, xp: 0, next_level_xp: null }}
          paths={[path]}
          onOpen={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Locked')).toBeInTheDocument()
    expect(screen.getByText(/Not in your network yet/i)).toBeInTheDocument()
    expect(screen.getByText(/Unlock to access services/i)).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: /Open Exchange/i })).not.toBeInTheDocument()
  })
})
