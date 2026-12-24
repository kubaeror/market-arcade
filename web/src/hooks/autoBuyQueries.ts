import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { autoBuyApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import type { AutoBuyRuleRequest, AutoBuyRuleUpdate, AutoBuyRulesResponse } from '../api/types'

export function useAutoBuyRules(enabled = true) {
  return useQuery({
    queryKey: queryKeys.autoBuyRules,
    queryFn: autoBuyApi.list,
    enabled,
    staleTime: 3_000,
  })
}

function useAutoBuyMutation<TVariables>(
  mutationFn: (variables: TVariables) => Promise<AutoBuyRulesResponse>,
) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn,
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.autoBuyRules, data)
    },
  })
}

export function useCreateAutoBuyRule() {
  return useAutoBuyMutation((body: AutoBuyRuleRequest) => autoBuyApi.create(body))
}

export function useUpdateAutoBuyRule() {
  return useAutoBuyMutation(
    ({ id, body }: { id: string; body: AutoBuyRuleUpdate }) => autoBuyApi.update(id, body),
  )
}

export function useToggleAutoBuyRule() {
  return useAutoBuyMutation(
    ({ id, enabled }: { id: string; enabled?: boolean }) => autoBuyApi.toggle(id, enabled),
  )
}

export function useDeleteAutoBuyRule() {
  return useAutoBuyMutation((id: string) => autoBuyApi.remove(id))
}
