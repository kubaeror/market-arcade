/** Trade journal annotation endpoints. */

import { api } from '../client'
import type {
  TradeJournalDeleteResponse,
  TradeJournalListResponse,
  TradeJournalNoteRequest,
  TradeJournalNoteResponse,
} from '../types'

export const tradeJournalApi = {
  list: () => api.get<TradeJournalListResponse>('/trade-journal'),
  put: (entryId: string, body: TradeJournalNoteRequest) =>
    api.put<TradeJournalNoteResponse>(
      `/trade-journal/${encodeURIComponent(entryId)}`,
      body,
    ),
  remove: (entryId: string) =>
    api.del<TradeJournalDeleteResponse>(
      `/trade-journal/${encodeURIComponent(entryId)}`,
    ),
}
