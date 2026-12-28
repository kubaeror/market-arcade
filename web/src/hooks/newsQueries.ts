import { useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  analystApi,
  fetchAllConsensus,
  fetchConsensusMovers,
  newsApi,
  type NewsListParams,
} from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import type { GazetteFirmReport } from '../api/types'

export function useNewsList(params: NewsListParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.newsList(params as Record<string, unknown>),
    queryFn: () => newsApi.list(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 3_000,
  })
}

export function useNewsDetail(id: string | null) {
  return useQuery({
    queryKey: queryKeys.newsDetail(id ?? ''),
    queryFn: () => newsApi.detail(id ?? ''),
    enabled: Boolean(id),
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useMarkNewsRead() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => newsApi.markRead(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
    },
  })
}

export function useGazetteList() {
  return useQuery({
    queryKey: queryKeys.gazette,
    queryFn: newsApi.gazetteList,
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useGazetteIssue(issue: number | null, enabled = true) {
  return useQuery({
    queryKey: queryKeys.gazetteDetail(issue ?? 0),
    queryFn: () => newsApi.gazetteIssue(issue ?? 0),
    enabled: Boolean(issue) && enabled,
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useWires(channel: string, enabled = true) {
  return useQuery({
    queryKey: queryKeys.wiresList(channel),
    queryFn: () => newsApi.wires(channel, undefined, 60),
    enabled,
    staleTime: 4_000,
  })
}

export function useRegime() {
  return useQuery({
    queryKey: queryKeys.regime,
    queryFn: newsApi.regime,
    staleTime: 5_000,
  })
}

export function useConsensusAll(enabled = true) {
  return useQuery({
    queryKey: queryKeys.consensusAll,
    queryFn: fetchAllConsensus,
    enabled,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useConsensusMovers(enabled = true) {
  return useQuery({
    queryKey: queryKeys.consensusMovers,
    queryFn: () => fetchConsensusMovers(5),
    enabled,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useSentiment() {
  return useQuery({
    queryKey: queryKeys.sentiment,
    queryFn: analystApi.sentiment,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useAnalystTrackRecords() {
  return useQuery({
    queryKey: queryKeys.analystTrackRecords,
    queryFn: analystApi.trackRecords,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export interface FirmReportRow extends GazetteFirmReport {
  issue_number: number
  published_at_ms: number
}

/** Firm reports archived in the most recent Gazette issues. */
export function useFirmReports(limitIssues = 4) {
  const gazette = useGazetteList()
  const issues = (gazette.data?.items ?? []).slice(0, limitIssues).map((item) => item.issue_number)
  const details = useQueries({
    queries: issues.map((issue) => ({
      queryKey: queryKeys.gazetteDetail(issue),
      queryFn: () => newsApi.gazetteIssue(issue),
      staleTime: QUERY_STALE_MS.staticContent,
    })),
  })
  const reports: FirmReportRow[] = []
  details.forEach((query, index) => {
    const issue = issues[index]
    if (!issue || !query.data) {
      return
    }
    for (const report of query.data.firm_reports ?? []) {
      reports.push({
        ...report,
        issue_number: issue,
        published_at_ms: query.data.published_at_ms,
      })
    }
  })
  reports.sort(
    (a, b) => b.published_at_ms - a.published_at_ms || b.issue_number - a.issue_number,
  )
  return {
    reports,
    loading: gazette.isLoading || details.some((query) => query.isLoading),
    error: gazette.error ?? details.find((query) => query.error)?.error ?? null,
    refetch: () => {
      void gazette.refetch()
      for (const query of details) {
        void query.refetch()
      }
    },
  }
}
