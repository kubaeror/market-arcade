// Trade Journal annotations DTOs.

export interface TradeJournalAnnotation {
  entry_id: string
  tags: string[]
  note: string
  thesis: string
  updated_at_ms: number
}

export interface TradeJournalListResponse {
  revision: number
  world_time_ms: number
  profile_id: string
  items: TradeJournalAnnotation[]
  total: number
}

export interface TradeJournalNoteResponse {
  revision: number
  world_time_ms: number
  note: TradeJournalAnnotation
}

export interface TradeJournalDeleteResponse {
  revision: number
  world_time_ms: number
  entry_id: string
  removed: boolean
}

export interface TradeJournalNoteRequest {
  tags?: string[]
  note?: string
  thesis?: string
}
