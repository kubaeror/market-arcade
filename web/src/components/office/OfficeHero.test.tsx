import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import { OfficeHero } from './OfficeHero'

function renderHero(profileName: string | undefined) {
  return render(
    <MemoryRouter>
      <OfficeHero
      profileId="p_1"
      profileName={profileName}
      themeName="Neon Loft"
      visits={3}
      dirty={false}
      saving={false}
      onSave={vi.fn()}
      onReset={vi.fn()}
      onPreview={vi.fn()}
      />
    </MemoryRouter>,
  )
}

describe('OfficeHero', () => {
  it('uses the active profile name in the hero heading', () => {
    renderHero('Alice')
    expect(screen.getByRole('heading', { name: "Alice's private office" })).toBeInTheDocument()
  })

  it('falls back to a generic heading when profileName is unavailable', () => {
    renderHero(undefined)
    expect(screen.getByRole('heading', { name: 'Your private office' })).toBeInTheDocument()
    expect(screen.queryByText(/undefined/i)).not.toBeInTheDocument()
  })
})
