import { Link } from 'react-router-dom'
import { Briefcase, Check, Eye, ExternalLink, RotateCcw, Save } from 'lucide-react'

import { Badge } from '../ui/Badge'
import { Button, buttonClasses } from '../ui/Button'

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
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(128,108,245,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(124,92,191,0.12), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender/35 bg-lavender/10 text-lavender shadow-[0_0_28px_-10px_rgba(128,108,245,0.8)]">
              <Briefcase className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender/80">Trader HQ · Office</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                {profileName ? `${profileName}'s private office` : 'Your private office'}
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Decorate a layered room with themes, furniture, wall and floor decor, trophies and
                showcased items from your inventory. Purely cosmetic — zero effect on markets,
                valuation, MIB, leagues or progression.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender">{themeName}</Badge>
                <Badge tone="neutral">{visits} visit{visits === 1 ? '' : 's'}</Badge>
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
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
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
            <Link
              to={`/office/public/${encodeURIComponent(profileId)}`}
              className={buttonClasses('ghost', 'sm')}
            >
              <ExternalLink className="size-3.5" aria-hidden /> Visit public page
            </Link>
          </div>
        </div>
      </section>
  )
}
