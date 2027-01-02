import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { GpuImportPreview, GpuImportRequest } from './api';

const nav: ShellNav = {
  person: { display_name: 'Generated tester', roles: ['Admin'] },
  sections: [
    { title: 'Settings', entries: [{ plugin: 'planner', path: '/admin/settings/gpu', label: 'GPU and planning' }] },
  ],
};

const preview: GpuImportPreview = {
  source: 'in_cluster',
  nodes: [
    { name: 'gpu-a', ready: true, cordoned: false, gpuCount: 2, allocatable: 2, model: 'NVIDIA-L40S', memoryGb: 45 },
    { name: 'gpu-b', ready: false, cordoned: true, gpuCount: 1, allocatable: 1, model: null, memoryGb: null },
  ],
  nodesWithoutGpus: 1,
  added: [
    { id: 'gpu-a-g1', node: 'gpu-a', gpuIndex: 1, memoryGb: 45, model: 'NVIDIA-L40S', ready: true, cordoned: false, importable: true, note: null },
    {
      id: 'gpu-b-g0',
      node: 'gpu-b',
      gpuIndex: 0,
      memoryGb: null,
      model: null,
      ready: false,
      cordoned: true,
      importable: false,
      note: 'The node has no nvidia.com/gpu.memory label; add this GPU by hand with its memory.',
    },
  ],
  changed: [
    { id: 'lab-a', node: 'gpu-a', gpuIndex: 0, memoryGb: 48, clusterMemoryGb: 45, bookedTurns: 0, ready: true, cordoned: false },
  ],
  missing: [{ id: 'lab-old', node: 'old-node', gpuIndex: 0, bookedTurns: 3, reason: 'The cluster has no node named old-node.' }],
  unchanged: 0,
};

function open() {
  return renderStudio({ plugins, nav, path: '/admin/settings/gpu' });
}

describe('Import GPUs from the cluster', () => {
  it('reviews_the_diff_and_applies_the_chosen_changes_with_a_reason', async () => {
    const sent: GpuImportRequest[] = [];
    server.use(
      serveApi('/api/planner/gpus', []),
      serveApi('/api/planner/gpus/import', preview),
      http.post('*/api/planner/gpus/import', async ({ request }) => {
        sent.push((await request.json()) as GpuImportRequest);
        return HttpResponse.json({ added: ['gpu-a-g1'], updated: ['lab-a'], retired: ['lab-old'] });
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Import from cluster' }));
    const dialog = await screen.findByRole('dialog', { name: 'Import GPUs from the cluster' });
    expect(await within(dialog).findByText('2 GPU nodes found, 1 nodes without GPUs skipped. 0 GPUs already match the list.')).toBeInTheDocument();
    expect(within(dialog).getAllByText('Cordoned')).toHaveLength(2);
    expect(within(dialog).getAllByText('Not ready')).toHaveLength(2);
    expect(within(dialog).getByLabelText('Import gpu-a-g1')).toBeChecked();
    expect(within(dialog).getByLabelText('Import gpu-b-g0')).toBeDisabled();
    expect(within(dialog).getByText(/no nvidia.com\/gpu.memory label/)).toBeInTheDocument();
    expect(within(dialog).getByText('48 GB to 45 GB')).toBeInTheDocument();
    const retire = within(dialog).getByLabelText('Take lab-old out of service');
    expect(retire).not.toBeChecked();
    await user.click(retire);
    const apply = within(dialog).getByRole('button', { name: 'Apply' });
    expect(apply).toBeDisabled();
    await user.type(within(dialog).getByLabelText('Reason for the override'), 'Node retired by the vendor');
    expect(apply).toBeEnabled();
    await user.click(apply);
    expect(await screen.findByText(/Imported: 1 added, 1 updated, 1 taken out of service/)).toBeInTheDocument();
    expect(sent).toEqual([
      { add: ['gpu-a-g1'], update: ['lab-a'], retire: ['lab-old'], overrideReason: 'Node retired by the vendor' },
    ]);
    expect(screen.queryByRole('dialog', { name: 'Import GPUs from the cluster' })).not.toBeInTheDocument();
  });

  it('says_what_to_fix_when_rbac_is_missing_and_keeps_manual_entry', async () => {
    server.use(
      serveApi('/api/planner/gpus', []),
      http.get('*/api/planner/gpus/import', () =>
        HttpResponse.json(
          {
            code: 'cluster_forbidden',
            message: 'The cluster does not let the studio list nodes (HTTP 403). Apply deploy/k8s/studio-server-rbac.yaml.',
          },
          { status: 502 },
        ),
      ),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Import from cluster' }));
    const dialog = await screen.findByRole('dialog', { name: 'Import GPUs from the cluster' });
    expect(await within(dialog).findByText('The cluster does not allow reading nodes')).toBeInTheDocument();
    expect(within(dialog).getByText(/studio-server-rbac.yaml. You can still add GPUs by hand./)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: 'Add a GPU' }));
    expect(screen.getByRole('form', { name: 'Add a GPU' })).toBeInTheDocument();
  });

  it('names_unreachable_and_unlabelled_clusters', async () => {
    let code = 'cluster_unreachable';
    server.use(
      serveApi('/api/planner/gpus', []),
      http.get('*/api/planner/gpus/import', () =>
        HttpResponse.json({ code, message: 'Generated problem.' }, { status: 502 }),
      ),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Import from cluster' }));
    expect(await screen.findByText('The cluster cannot be reached')).toBeInTheDocument();
    code = 'cluster_no_gpus';
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('No GPU labels found in the cluster')).toBeInTheDocument();
  });
});
