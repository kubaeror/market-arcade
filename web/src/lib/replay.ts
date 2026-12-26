/** Tape Replay read-only model, event discovery and pure timeline reducer.
 * Replay never mutates the world and never fabricates order-book snapshots:
 * it projects stored candles, Global Tape prints, newsroom headlines and the
 * profile's own orders onto a scrubbable world-time cursor.
 *
 * Replay event details intentionally use the compact cent convention
 * (`125¢`) alongside prices shown as per-unit contract/tape values; this is a
 * documented presentation convention, not raw server cents. */


import type { Candle, NewsArticle, OrderView, TapeEntry } from '../api/types'
import { resolveSkuName, type SkuNameSource } from './itemNames'

export type ReplayEventKind = 'big_print' | 'auction' | 'quiet_leak' | 'event' | 'own_trade'

export interface ReplayEventOption {
  id: string
  kind: ReplayEventKind
  label: string
  detail: string
  sku: string | null
  atMs: number
  sourceId?: string
}

export function buildReplayEvents(input: {
  tape?: TapeEntry[]
  ownTape?: TapeEntry[]
  news?: NewsArticle[]
  profileId?: string | null
  names?: SkuNameSource
}): ReplayEventOption[] {
  const options: ReplayEventOption[] = []
  const seen = new Set<string>()
  const push = (option: ReplayEventOption) => {
    if (!seen.has(option.id)) {
      seen.add(option.id)
      options.push(option)
    }
  }
  for (const entry of input.tape ?? []) {
    if (entry.big_print) {
      push({
        id: `big-${entry.id}`,
        kind: 'big_print',
        label: `Big print · ${resolveSkuName(entry.sku, input.names)}`,
        detail: `${entry.qty} × ${entry.unit_price_cents}¢ on ${entry.venue}`,
        sku: entry.sku,
        atMs: entry.world_time_ms,
        sourceId: String(entry.id),
      })
    }
    if (entry.venue === 'auction' || entry.venue === 'liquidation') {
      push({
        id: `auction-${entry.id}`,
        kind: 'auction',
        label: `Lot settlement · ${resolveSkuName(entry.sku, input.names)}`,
        detail: `${entry.qty} × ${entry.unit_price_cents}¢ · ${entry.venue}`,
        sku: entry.sku,
        atMs: entry.world_time_ms,
        sourceId: String(entry.id),
      })
    }
  }
  for (const entry of input.ownTape ?? []) {
    const actor = input.profileId
    if (actor && entry.buyer_id !== actor && entry.seller_id !== actor) {
      continue
    }
    push({
      id: `own-${entry.id}`,
      kind: 'own_trade',
      label: `Your fill · ${resolveSkuName(entry.sku, input.names)}`,
      detail: `${entry.qty} × ${entry.unit_price_cents}¢ on ${entry.venue}`,
      sku: entry.sku,
      atMs: entry.world_time_ms,
      sourceId: String(entry.id),
    })
  }
  for (const article of input.news ?? []) {
    if (article.category === 'quiet_desk' || (article.category === 'rumours' && article.is_rumor)) {
      push({
        id: `news-${article.id}`,
        kind: 'quiet_leak',
        label: article.headline,
        detail: 'Rumour / Quiet Desk leak coverage',
        sku: article.related_skus[0] ?? null,
        atMs: article.world_time_ms,
        sourceId: article.id,
      })
    } else {
      push({
        id: `news-${article.id}`,
        kind: 'event',
        label: article.headline,
        detail: `${article.channel}${article.event_id ? ` · event ${article.event_id}` : ''}`,
        sku: article.related_skus[0] ?? null,
        atMs: article.world_time_ms,
        sourceId: article.id,
      })
    }
  }
  options.sort((a, b) => b.atMs - a.atMs)
  return options
}

export type ReplaySpeed = 1 | 2 | 4

export interface ReplayState {
  eventId: string | null
  sku: string | null
  atMs: number | null
  windowStartMs: number | null
  windowEndMs: number | null
  cursorMs: number | null
  playing: boolean
  speed: ReplaySpeed
}

export const INITIAL_REPLAY_STATE: ReplayState = {
  eventId: null,
  sku: null,
  atMs: null,
  windowStartMs: null,
  windowEndMs: null,
  cursorMs: null,
  playing: false,
  speed: 1,
}

export type ReplayAction =
  | { type: 'select_event'; event: ReplayEventOption; window?: { startMs: number; endMs: number } | null }
  | { type: 'set_window'; startMs: number; endMs: number }
  | { type: 'scrub'; cursorMs: number }
  | { type: 'play' }
  | { type: 'pause' }
  | { type: 'toggle_play' }
  | { type: 'set_speed'; speed: ReplaySpeed }
  | { type: 'tick'; deltaMs: number }
  | { type: 'reset' }

function clampCursor(cursor: number, start: number | null, end: number | null): number {
  if (start != null && end != null) {
    return Math.min(end, Math.max(start, cursor))
  }
  return cursor
}

export function replayReducer(state: ReplayState, action: ReplayAction): ReplayState {
  switch (action.type) {
    case 'select_event': {
      const window = action.window ?? null
      const start = window && window.endMs > window.startMs ? window.startMs : null
      const end = window && window.endMs > window.startMs ? window.endMs : null
      const cursor = start != null && end != null ? clampCursor(action.event.atMs, start, end) : action.event.atMs
      return {
        ...state,
        eventId: action.event.id,
        sku: action.event.sku,
        atMs: action.event.atMs,
        windowStartMs: start,
        windowEndMs: end,
        cursorMs: cursor,
        playing: false,
      }
    }
    case 'set_window': {
      const start = Math.min(action.startMs, action.endMs)
      const end = Math.max(action.startMs, action.endMs)
      const anchor = state.cursorMs ?? state.atMs ?? start
      return {
        ...state,
        windowStartMs: start,
        windowEndMs: end,
        cursorMs: clampCursor(anchor, start, end),
      }
    }
    case 'scrub':
      return {
        ...state,
        cursorMs: clampCursor(action.cursorMs, state.windowStartMs, state.windowEndMs),
        playing: false,
      }
    case 'play':
      return state.cursorMs == null ? state : { ...state, playing: true }
    case 'pause':
      return { ...state, playing: false }
    case 'toggle_play':
      return state.cursorMs == null ? state : { ...state, playing: !state.playing }
    case 'set_speed':
      return { ...state, speed: action.speed }
    case 'tick': {
      if (!state.playing || state.cursorMs == null) {
        return state
      }
      const next = state.cursorMs + Math.max(0, action.deltaMs) * state.speed
      if (state.windowEndMs != null && next >= state.windowEndMs) {
        return { ...state, cursorMs: state.windowEndMs, playing: false }
      }
      return { ...state, cursorMs: clampCursor(next, state.windowStartMs, state.windowEndMs) }
    }
    case 'reset':
      return { ...INITIAL_REPLAY_STATE }
    default:
      return state
  }
}

export interface ReplayTimelineBounds {
  startMs: number
  endMs: number
}

/** Computes timeline bounds from candles, moving the focus time inside the
 * recorded candle window when possible. */
export function replayTimelineBounds(
  candles: Candle[],
  focusMs: number | null,
  fallbackWindowMs = 12 * 3_600_000,
): ReplayTimelineBounds {
  if (candles.length === 0) {
    const center = focusMs ?? 0
    return { startMs: center - fallbackWindowMs, endMs: center }
  }
  const first = candles[0].start_ms
  const last = candles[candles.length - 1]
  const end = Math.max(last.start_ms + 300_000, last.start_ms)
  const focus = focusMs ?? end
  if (focus >= first && focus <= end) {
    const span = Math.max(focus - first, 3_600_000)
    return { startMs: Math.max(first, focus - Math.min(span, fallbackWindowMs * 2)), endMs: end }
  }
  if (focus > end) {
    const span = Math.max(end - first, 3_600_000)
    return { startMs: Math.max(first, end - Math.min(span, fallbackWindowMs * 2)), endMs: end }
  }
  return { startMs: first, endMs: end }
}

export interface ReplaySnapshot {
  prints: TapeEntry[]
  headlines: NewsArticle[]
  orders: OrderView[]
  candles: Candle[]
  progressBps: number
}

/** Projects stored history up to the cursor time. */
export function replaySnapshot(
  state: Pick<ReplayState, 'cursorMs' | 'windowStartMs' | 'windowEndMs' | 'sku'>,
  data: {
    prints: TapeEntry[]
    headlines: NewsArticle[]
    orders: OrderView[]
    candles: Candle[]
  },
): ReplaySnapshot {
  const cursor = state.cursorMs
  if (cursor == null) {
    return { prints: [], headlines: [], orders: [], candles: [], progressBps: 0 }
  }
  const prints = data.prints
    .filter((entry) => (state.sku ? entry.sku === state.sku : true) && entry.world_time_ms <= cursor)
    .sort((a, b) => b.world_time_ms - a.world_time_ms)
  const headlines = data.headlines
    .filter((article) => article.world_time_ms <= cursor)
    .sort((a, b) => b.world_time_ms - a.world_time_ms)
  const orders = data.orders
    .filter((order) => order.created_at_ms <= cursor && (!state.sku || order.sku === state.sku))
    .sort((a, b) => b.created_at_ms - a.created_at_ms)
  const candles = data.candles.filter((candle) => candle.start_ms <= cursor)
  let progressBps = 0
  if (state.windowStartMs != null && state.windowEndMs != null && state.windowEndMs > state.windowStartMs) {
    const fraction = Math.min(
      1,
      Math.max(0, (cursor - state.windowStartMs) / (state.windowEndMs - state.windowStartMs)),
    )
    progressBps = Math.round(fraction * 10_000)
  }
  return { prints, headlines, orders, candles, progressBps }
}

export const REPLAY_SCOPE_NOTE =
  'Replay is read-only and rebuilt from stored candles, Global Tape prints, newsroom headlines and your own orders. Historical order-book snapshots are not recorded in v1, so no depth is fabricated.'
