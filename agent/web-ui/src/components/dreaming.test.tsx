import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import type { DreamingDashboard, DreamingReport } from '@/lib/dreaming';
import { DreamingReportList, DreamingReportView } from './dreaming';
import { reportStatus } from './dreaming-list';

const report: DreamingReport = {
  schema_version: 1,
  id: 'dream-test',
  created_at: '2026-10-06T00:00:00Z',
  summary: 'Inventory findings',
  considered: 2,
  omitted: 1,
  changes: [],
  status: 'proposed',
  decisions: [],
};

const noop = () => {};

function listHtml(dashboard: DreamingDashboard, open?: DreamingReport) {
  return renderToStaticMarkup(
    <DreamingReportList
      dashboard={dashboard}
      report={open}
      enabled
      busy={false}
      onOpen={noop}
      onClose={noop}
      onDecision={noop}
    />,
  );
}

it('shows an honest empty report and disables applying it', () => {
  const html = renderToStaticMarkup(<DreamingReportView report={report} enabled busy={false} onDecision={noop} />);

  expect(html).toContain('No changes proposed');
  expect(html).toContain('outside this report');
  expect(html).toMatch(/disabled=""[^>]*>Apply report/);
});

it('keeps undo visible for applied reports and locks changes while paused', () => {
  const html = renderToStaticMarkup(
    <DreamingReportView report={{ ...report, status: 'applied' }} enabled={false} busy={false} onDecision={noop} />,
  );

  expect(html).toMatch(/disabled=""[^>]*>Undo report/);
  expect(html).toContain('Undo keeps any newer findings');
});

it('escapes untrusted report copy in the list', () => {
  const html = listHtml({ reports: [{ ...report, changes: [], summary: '<script>evil()</script>' }], jobs: [], canGenerate: true });

  expect(html).not.toContain('<script>');
  expect(html).toContain('&lt;script&gt;');
});

it('opens only the selected report, under its own row', () => {
  const other = { ...report, id: 'dream-other', summary: 'Other report', changes: [] };
  const html = listHtml({ reports: [{ ...report, changes: [] }, other], jobs: [], canGenerate: true }, report);

  expect(html.match(/aria-expanded="true"/g)).toHaveLength(1);
  expect(html.indexOf('No changes proposed')).toBeGreaterThan(html.indexOf('Inventory findings'));
  expect(html.indexOf('No changes proposed')).toBeLessThan(html.indexOf('Other report'));
});

it('names each report by what it needs from the reader', () => {
  expect(reportStatus({ status: 'proposed' })).toBe('Needs review');
  expect(reportStatus({ status: 'applied' })).toBe('Applied');
  expect(reportStatus({ status: 'applied', in_effect: false })).toBe('No longer in effect');
  expect(reportStatus({ status: 'dismissed' })).toBe('Dismissed');
});
