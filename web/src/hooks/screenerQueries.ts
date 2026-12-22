import { useQuery } from '@tanstack/react-query'

import { fetchAllConsensus, fetchAllMarketItems } from '../api/domainApi'
import { fetchAllVaultIntake } from '../api/vaultIntake'
import { queryKeys } from '../api/queryKeys'

/**
 * Loads the full read-only screener dataset (market summaries, analyst
 * consensus and VAULT intake state) through existing documented endpoints.
 * The world ticker skips this query root; it polls on its own interval and
 * refreshes on demand so alerts evaluate on poll without hammering the API.
 */
export function useScreenerData(enabled = true) {
  return useQuery({
    queryKey: queryKeys.screener,
    queryFn: async () => {
      const [marketItems, consensus, intake] = await Promise.all([
        fetchAllMarketItems(),
        fetchAllConsensus(),
        fetchAllVaultIntake(),
      ])
      return { marketItems, consensus, intake }
    },
    enabled,
    staleTime: 10_000,
    refetchInterval: 20_000,
  })
}
