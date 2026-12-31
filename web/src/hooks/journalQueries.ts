import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { tradeJournalApi } from '../api/domainApi'
import { marketApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import type {
  TradeJournalAnnotation,
  TradeJournalListResponse,
  TradeJournalNoteRequest,
} from '../api/types'
import { useMe } from './queries'
import { useQuietHistory } from './venueQueries'

export function useTradeJournal(enabled = true) {
  return useQuery({
    queryKey: queryKeys.tradeJournal,
    queryFn: tradeJournalApi.list,
    enabled,
    staleTime: 5_000,
  })
}

export function useSaveTradeJournalNote() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ entryId, body }: { entryId: string; body: TradeJournalNoteRequest }) =>
      tradeJournalApi.put(entryId, body),
    onSuccess: (data) => {
      queryClient.setQueryData<TradeJournalListResponse>(queryKeys.tradeJournal, (current) => {
        if (!current) {
          return current
        }
        const rest = current.items.filter((item) => item.entry_id !== data.note.entry_id)
        const items: TradeJournalAnnotation[] = [...rest, data.note].sort((a, b) =>
          a.entry_id.localeCompare(b.entry_id),
        )
        return {
          ...current,
          revision: data.revision,
          world_time_ms: data.world_time_ms,
          items,
          total: items.length,
        }
      })
      void queryClient.invalidateQueries({ queryKey: queryKeys.tradeJournal })
    },
  })
}

export function useDeleteTradeJournalNote() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (entryId: string) => tradeJournalApi.remove(entryId),
    onSuccess: (data, entryId) => {
      queryClient.setQueryData<TradeJournalListResponse>(queryKeys.tradeJournal, (current) => {
        if (!current) {
          return current
        }
        const items = current.items
          .filter((item) => item.entry_id !== entryId)
          .sort((a, b) => a.entry_id.localeCompare(b.entry_id))
        return {
          ...current,
          revision: data.revision,
          world_time_ms: data.world_time_ms,
          items,
          total: items.length,
        }
      })
    },
  })
}

/** Raw sources used to reconstruct the private trade journal on the client. */
export function useJournalSources(enabled = true) {
  const me = useMe(enabled)
  const profileId = me.data?.id
  const tape = useQuery({
    queryKey: [...queryKeys.tapeRoot, { actor: profileId, limit: 200, journal: true }] as const,
    queryFn: () => marketApi.tape({ actor: profileId, limit: 200 }),
    enabled: enabled && Boolean(profileId),
    staleTime: 3_000,
  })
  const cipherUnlocked = Boolean(me.data?.contacts?.cipher_nowak?.unlocked)
  const quiet = useQuietHistory(enabled && cipherUnlocked)
  return { me, tape, quiet, cipherUnlocked }
}
