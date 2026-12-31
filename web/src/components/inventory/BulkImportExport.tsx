import { BulkImportExportImport } from './BulkImportExportImport'
import { BulkImportExportTemplates } from './BulkImportExportTemplates'
import {
  useBulkImportExport,
  type BulkImportExportProps,
  type TemplateRunLegResult,
  type TemplateRunSummary,
} from './useBulkImportExport'

export type { BulkImportExportProps, TemplateRunLegResult, TemplateRunSummary }

/** T26 validated CSV export/import + saved guarded basket templates.
 * Import only fills fields after an explicit preview/apply step and templates
 * only run after a second inline confirmation; nothing auto-executes. */
export function BulkImportExport(props: BulkImportExportProps) {
  const {
    csvText,
    setCsvText,
    parseResult,
    importNotice,
    importError,
    templateName,
    setTemplateName,
    savingTemplate,
    templateActionError,
    confirmTemplateId,
    confirmChecked,
    setConfirmChecked,
    runningTemplateId,
    runResult,
    loadedTemplateName,
    runParse,
    onFileChange,
    exportCsv,
    applyImport,
    saveTemplate,
    deleteTemplate,
    loadTemplate,
    confirmRun,
    toggleRunConfirm,
    cancelRunConfirm,
    showTemplates,
    shownTemplates,
    errorText,
    templateBusy,
    currentTemplateLegs,
    onSaveTemplate,
    onDeleteTemplate,
    onRunTemplate,
  } = useBulkImportExport(props)

  return (
    <section
      aria-label="Bulk CSV transfer and basket templates"
      data-testid="bulk-import-export"
      className="space-y-3 rounded-card border border-line bg-bg/40 p-2.5 text-micro"
    >
      <BulkImportExportImport
        exportRows={props.exportRows}
        names={props.names}
        csvText={csvText}
        onCsvTextChange={setCsvText}
        parseResult={parseResult}
        importError={importError}
        importNotice={importNotice}
        onFileChange={onFileChange}
        onPreview={() => runParse(csvText)}
        onExport={exportCsv}
        onApplyImport={applyImport}
      />

      {showTemplates && (
        <BulkImportExportTemplates
          names={props.names}
          templates={shownTemplates}
          currentTemplateLegs={currentTemplateLegs}
          onSaveTemplate={onSaveTemplate}
          onDeleteTemplate={onDeleteTemplate}
          onRunTemplate={onRunTemplate}
          templateBusy={templateBusy}
          errorText={errorText}
          templateActionError={templateActionError}
          templateName={templateName}
          onTemplateNameChange={setTemplateName}
          savingTemplate={savingTemplate}
          confirmTemplateId={confirmTemplateId}
          confirmChecked={confirmChecked}
          onConfirmCheckedChange={setConfirmChecked}
          runningTemplateId={runningTemplateId}
          runResult={runResult}
          loadedTemplateName={loadedTemplateName}
          onSave={saveTemplate}
          onDelete={deleteTemplate}
          onLoad={loadTemplate}
          onConfirmRun={confirmRun}
          onToggleRunConfirm={toggleRunConfirm}
          onCancelRunConfirm={cancelRunConfirm}
        />
      )}
    </section>
  )
}
