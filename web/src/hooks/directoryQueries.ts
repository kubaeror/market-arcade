import { useQuery } from '@tanstack/react-query'

import { agentsApi, type AgentDirectoryParams } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { normalizeAgentDirectoryQuery } from '../lib/cursorPagination'

/** Bounded, filterable generated-agent directory page (server cursor). */
export function useAgentsDirectory(params: AgentDirectoryParams = {}, enabled = true) {
  const safe = normalizeAgentDirectoryQuery(params)
  return useQuery({
    queryKey: queryKeys.agents.directory(safe),
    queryFn: () => agentsApi.directory(safe),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  })
}

/** Public generated-agent profile by firm id (active or archived). */
export function useAgentProfile(agentId: string | null | undefined) {
  return useQuery({
    queryKey: queryKeys.agents.profile(agentId ?? ''),
    queryFn: () => agentsApi.profile(agentId ?? ''),
    enabled: Boolean(agentId),
    staleTime: 5_000,
  })
}

/** Public config-gated factions/syndicates and seasonal narrative arcs. */
export function useNarratives() {
  return useQuery({
    queryKey: queryKeys.agents.narratives,
    queryFn: () => agentsApi.narratives(),
    staleTime: 5_000,
  })
}

/** Public legacy hall: archived former stats, obituaries and seasonal arcs. */
export function useLegacyHall() {
  return useQuery({
    queryKey: queryKeys.agents.legacyHall,
    queryFn: () => agentsApi.legacyHall(),
    staleTime: 5_000,
  })
}
