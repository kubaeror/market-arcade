import { Link } from 'react-router-dom'
import { ExternalLink, Save } from 'lucide-react'

import type { OfficeCatalogView, OfficeDisplayView, OfficeLayout, OfficeThemeView } from '../../api/types'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { Modal } from '../ui/Modal'
import { OfficeScene } from './OfficeScene'

export function OfficePreviewModal({
  open,
  onClose,
  onSave,
  dirty,
  saving,
  profileId,
  profileName,
  theme,
  layout,
  catalog,
  displayItems,
  resolveDisplayImage,
}: {
  open: boolean
  onClose: () => void
  onSave: () => void
  dirty: boolean
  saving: boolean
  profileId: string
  profileName: string | undefined
  theme: OfficeThemeView | undefined
  layout: OfficeLayout
  catalog: OfficeCatalogView
  displayItems: OfficeDisplayView[]
  resolveDisplayImage: (view: OfficeDisplayView) => string | undefined
}) {
  return (
      <Modal
        open={open}
        onClose={onClose}
        title="Public office preview"
        description="Read-only preview of the current draft. Visitors only see the saved layout, public guestbook notes and visit count — never balances or private inventory."
        size="xl"
        footer={
          <>
            <Button variant="ghost" onClick={onClose}>
              Close
            </Button>
            <Button
              variant="secondary"
              onClick={onSave}
              disabled={!dirty || saving}
              leftIcon={<Save className="size-3.5" />}
            >
              Save layout
            </Button>
            <Link
              to={`/office/public/${encodeURIComponent(profileId)}`}
              onClick={onClose}
              className={buttonClasses('primary', 'md')}
            >
              <ExternalLink className="size-4" aria-hidden /> Open public page
            </Link>
          </>
        }
      >
        <div className="space-y-3">
          {dirty && (
            <p className="rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn">
              You have unsaved changes. The public page reflects the saved layout until you press
              Save layout.
            </p>
          )}
          <OfficeScene
            layout={layout}
            catalog={catalog}
            displayItems={displayItems}
            resolveDisplayImage={resolveDisplayImage}
          />
          <p className="text-[11px] text-text3">
            Public profile: <span className="text-text2">{profileName ?? 'This profile'}</span> ·
            Theme: <span className="text-text2">{theme?.name ?? layout.theme}</span> ·
            Signatures hidden until saved.
          </p>
        </div>
      </Modal>
  )
}
