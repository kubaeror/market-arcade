/** Rival firms and challenge endpoints. */

import { api } from '../client'
import type {
  ChallengeMutationResponse,
  RivalProfileResponse,
  RivalsResponse,
} from '../types'

export const rivalsApi = {
  list: () => api.get<RivalsResponse>('/rivals'),
  rival: (firmId: string) =>
    api.get<RivalProfileResponse>(`/rivals/${encodeURIComponent(firmId)}`),
  offerChallenge: (rivalId: string, templateId: string) =>
    api.post<ChallengeMutationResponse>('/challenges/offer', {
      rival_id: rivalId,
      template_id: templateId,
    }),
  accept: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/accept`,
      {},
    ),
  decline: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/decline`,
      {},
    ),
  claim: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/claim`,
      {},
    ),
}
