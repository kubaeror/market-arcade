import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { Category } from '../../api/types'
import { CategoryRail } from './CategoryRail'

const categories: Category[] = [
  { id: 'knives', name: 'Knives', slug: 'knives', order: 1 },
  { id: 'gloves', name: 'Gloves', slug: 'gloves', order: 2 },
  { id: 'rifles', name: 'Rifles', slug: 'rifles', order: 4 },
]

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="location">{`${location.pathname}${location.search}`}</output>
}

function renderRail(initial: string) {
  return render(
    <MemoryRouter initialEntries={[initial]}>
      <CategoryRail categories={categories} variant="vault" />
      <LocationProbe />
    </MemoryRouter>,
  )
}

describe('CategoryRail', () => {
  it('clears multi-category campaign params when picking a single category', async () => {
    const user = userEvent.setup()
    renderRail(
      '/vault?campaign=camp_00000002&campaign_applied=1&categories=knives,gloves&only_sale=1',
    )
    await user.click(screen.getByRole('button', { name: 'Rifles' }))
    const location = screen.getByTestId('location').textContent ?? ''
    expect(location).toContain('category=rifles')
    expect(location).not.toContain('categories=')
    expect(location).not.toContain('campaign=')
    expect(location).not.toContain('campaign_applied')
    expect(location).not.toContain('only_sale')
  })

  it('clears multi-category campaign params on For you while preserving unrelated filters', async () => {
    const user = userEvent.setup()
    renderRail(
      '/vault?campaign=camp_00000002&campaign_applied=1&categories=knives,gloves&only_sale=1&search=ak',
    )
    await user.click(screen.getByRole('button', { name: /For you/i }))
    const location = screen.getByTestId('location').textContent ?? ''
    expect(location).toContain('search=ak')
    expect(location).not.toContain('categories=')
    expect(location).not.toContain('campaign=')
    expect(location).not.toContain('campaign_applied')
    expect(location).not.toContain('only_sale')
  })
})
