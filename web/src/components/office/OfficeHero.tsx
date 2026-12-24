import { Briefcase, Check, Eye, ExternalLink, RotateCcw, Save } from 'lucide-react'

import { PageHeader } from '../layout/PageHeader'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'

export function OfficeHero({
  profileId,
  profileName,
  themeName,
  visits,
  dirty,
  saving,
  onSave,
  onReset,
  onPreview,
}: {
  profileId: string
  profileName: string | undefined
  themeName: string
  visits: number
  dirty: boolean
  saving: boolean
  onSave: () => void
  onReset: () => void
  onPreview: () => void
}) {
  return (
    <PageHeader
      hero
      icon={<Briefcase className="size-5" aria-hidden />}
      eyebrow="Trader HQ · Office"
      title={profileName ? `${profileName}'s private office` : 'Your private office'}
      subtitle="Decorate a layered room with themes, furniture, wall and floor decor, trophies and showcased items from your inventory. Purely cosmetic — zero effect on markets, valuation, MIB, leagues or progression."
      badges={
        <>
          <Badge tone="lavender">{themeName}</Badge>
          <Badge tone="neutral">
            {visits} visit{visits === 1 ? '' : 's'}
          </Badge>
          <Badge tone="profit">Cosmetic only</Badge>
          {dirty ? (
            <Badge tone="warn" dot>
              Unsaved changes
            </Badge>
          ) : (
            <Badge tone="neutral" className="gap-1">
              <Check className="size-3" aria-hidden /> Saved layout
            </Badge>
          )}
        </>
      }
      actions={
        <>
          <Button
            variant="primary"
            size="sm"
            onClick={onSave}
            loading={saving}
            disabled={!dirty || saving}
            leftIcon={<Save className="size-3.5" />}
          >
            Save layout
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={onReset}
            disabled={!dirty || saving}
            leftIcon={<RotateCcw className="size-3.5" />}
          >
            Reset
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={onPreview}
            leftIcon={<Eye className="size-3.5" />}
          >
            Preview public view
          </Button>
          <ButtonLink
            to={`/office/public/${encodeURIComponent(profileId)}`}
            variant="ghost"
            size="sm"
            leftIcon={<ExternalLink className="size-3.5" aria-hidden />}
          >
            Visit public page
          </ButtonLink>
        </>
      }
    />
  )
}
