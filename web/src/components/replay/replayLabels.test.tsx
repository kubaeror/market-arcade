import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { TapeEntry } from '../../api/types'
import {
  INITIAL_REPLAY_STATE,
  buildReplayEvents,
  replaySnapshot,
} from '../../lib/replay'
import { ReplayEventList } from './ReplayEventList'
import { ReplayTimelineControls } from './ReplayTimelineControls'

const RAW_SKU = 'skin-ak47-redline_ft_normal'

function tapeEntry(overrides: Partial<TapeEntry> = {}): TapeEntry {
  return {
    id: 1,
    world_time_ms: 2_000_000,
    sku: RAW_SKU,
    qty: 2,
    unit_price_cents: 1_500,
    gross_cents: 3_000,
    venue: 'market',
    buyer_id: 'p_1',
    seller_id: 'bot_1',
    side: 'buy',
    big_print: true,
    fee_cents: 0,
    ...overrides,
  }
}

describe('Replay item labels', () => {
  it('shows readable item names in event cards instead of raw SKUs', () => {
    const events = buildReplayEvents({
      tape: [
        tapeEntry({ id: 1, big_print: true }),
        tapeEntry({ id: 2, big_print: false, venue: 'auction' }),
      ],
      ownTape: [tapeEntry({ id: 3, big_print: false })],
      profileId: 'p_1',
    })
    render(
      <MemoryRouter>
        <ReplayEventList
          loadingEmpty={false}
          filteredEvents={events}
          selectedEventId={null}
          kindFilter="all"
          onKindFilterChange={vi.fn()}
          onSelectEvent={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Big print · AK-47 | Redline (Field-Tested)')).toBeInTheDocument()
    expect(screen.getByText('Lot settlement · AK-47 | Redline (Field-Tested)')).toBeInTheDocument()
    expect(screen.getByText('Your fill · AK-47 | Redline (Field-Tested)')).toBeInTheDocument()
    expect(screen.queryByText(new RegExp(RAW_SKU))).not.toBeInTheDocument()
  })

  it('shows readable item names in the timeline event header and SKU link', () => {
    const event = buildReplayEvents({
      tape: [tapeEntry()],
      ownTape: [],
      profileId: 'p_1',
    }).find((entry) => entry.kind === 'big_print')!
    const state = {
      ...INITIAL_REPLAY_STATE,
      eventId: event.id,
      sku: event.sku,
      atMs: event.atMs,
      windowStartMs: event.atMs - 1_800_000,
      windowEndMs: event.atMs + 1_800_000,
      cursorMs: event.atMs,
    }
    const snapshot = replaySnapshot(state, {
      prints: [tapeEntry()],
      headlines: [],
      orders: [],
      candles: [],
    })
    render(
      <MemoryRouter>
        <ReplayTimelineControls
          selectedEvent={event}
          activeSku={event.sku}
          state={state}
          snapshot={snapshot}
          timelinePrints={[tapeEntry()]}
          onScrub={vi.fn()}
          onTogglePlay={vi.fn()}
          onSetSpeed={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByRole('heading', { name: 'Big print · AK-47 | Redline (Field-Tested)' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'AK-47 | Redline (Field-Tested)' })).toBeInTheDocument()
    expect(screen.queryByText(new RegExp(RAW_SKU))).not.toBeInTheDocument()
  })
})
