/** Player office endpoints. */

import { api } from '../client'
import type {
  OfficeGuestbookResponse,
  OfficeLayout,
  OfficeLayoutSaveResponse,
  OfficePublicResponse,
  OfficeResponse,
  OfficeVisitResponse,
} from '../types'

export const officeApi = {
  get: () => api.get<OfficeResponse>('/office'),
  saveLayout: (layout: OfficeLayout) =>
    api.put<OfficeLayoutSaveResponse>('/office/layout', layout),
  publicOffice: (profileId: string) =>
    api.get<OfficePublicResponse>(
      `/office/public/${encodeURIComponent(profileId)}`,
    ),
  refreshGuestbook: () =>
    api.post<OfficeGuestbookResponse>('/office/refresh-guestbook', {}),
  visit: (profileId: string) =>
    api.post<OfficeVisitResponse>('/office/visit', { profile_id: profileId }),
}
